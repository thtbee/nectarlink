// SPDX-License-Identifier: MPL-2.0

use super::*;

impl Shared {
    /// Where received files go now.
    pub fn downloads_dir(&self) -> std::path::PathBuf {
        self.downloads_dir.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Where partly received files wait until complete (fallback when the
    /// destination folder can't host a `.nectarlink-incoming` folder).
    pub fn incoming_dir(&self) -> std::path::PathBuf {
        self.data_dir.join("incoming")
    }

    /// Marks a custom-destination `PHOTOS_GET` request to `peer` as in-flight
    /// so an incoming `FILES_OFFER` that arrives before `PHOTOS_SENDING` waits
    /// briefly for `set_incoming_save_to` to record the destination folder.
    pub(crate) fn begin_pending_photo_fetch(&self, peer: DeviceId) -> PendingPhotoFetchGuard<'_> {
        *lock(&self.pending_photo_fetches).entry(peer).or_insert(0) += 1;
        PendingPhotoFetchGuard { shared: self, peer }
    }

    /// Waits briefly when a custom-destination `PHOTOS_GET` to `peer` is still
    /// waiting for `PHOTOS_SENDING`, so `set_incoming_save_to` runs before
    /// `prepare_incoming_staging`.
    pub(crate) async fn wait_for_pending_photo_target(&self, peer: DeviceId, offer_id: &str) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        let key = (peer, offer_id.to_owned());
        loop {
            let notified = self.pending_photo_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let ready = {
                let has_target = lock(&self.incoming_targets).contains_key(&key);
                let pending = lock(&self.pending_photo_fetches).get(&peer).copied().unwrap_or(0);
                has_target || pending == 0
            };
            if ready {
                return;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return;
            }
        }
    }

    /// Remembers a custom save folder for an expected incoming transfer (e.g.
    /// PC-initiated Photos > Save to PC or photo backup), so the transfer
    /// stages and checks free space on that destination volume.
    pub(crate) fn set_incoming_save_to(&self, peer: DeviceId, id: &str, save_to: std::path::PathBuf) {
        let now = std::time::Instant::now();
        {
            let mut map = lock(&self.incoming_targets);
            map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
            map.entry((peer, id.to_owned()))
                .and_modify(|t| {
                    if t.staging_dir.is_none() {
                        t.save_to = save_to.clone();
                        t.updated_at = now;
                    }
                })
                .or_insert(IncomingTarget {
                    save_to,
                    staging_dir: None,
                    on_destination: false,
                    updated_at: now,
                });
        }
        self.pending_photo_notify.notify_waiters();
    }

    fn snapshot_remembered_roots_to_probe(
        &self,
        skip_save_to: &std::path::Path,
        priors: &[std::path::PathBuf],
    ) -> Vec<std::path::PathBuf> {
        let now = std::time::Instant::now();
        let unresponsive = {
            let mut u = lock(&self.unresponsive_staging_roots);
            u.retain(|_, at| now.duration_since(*at) < UNRESPONSIVE_ROOT_COOLDOWN);
            u.keys().cloned().collect::<std::collections::HashSet<_>>()
        };
        let roots: Vec<std::path::PathBuf> = lock(&self.remembered_staging_roots).iter().cloned().collect();
        roots
            .into_iter()
            .filter(|root| {
                if unresponsive.contains(root) {
                    return false;
                }
                let Some(parent) = root.parent() else { return false };
                parent != skip_save_to && !priors.iter().any(|p| p == parent)
            })
            .collect()
    }

    pub(in crate::node) fn mark_staging_root_unresponsive(&self, root: std::path::PathBuf) {
        lock(&self.unresponsive_staging_roots).insert(root, std::time::Instant::now());
    }

    /// Async entry point used by `transfer::receive`: keeps all mutexes dropped
    /// before filesystem I/O and bounds probes of remembered custom roots so an
    /// offline SMB/mapped drive never stalls brand-new transfers to Downloads.
    pub(crate) async fn prepare_incoming_staging_async(
        self: &Arc<Self>,
        peer: DeviceId,
        offer_id: &str,
    ) -> std::io::Result<(std::path::PathBuf, transfer::IncomingStaging)> {
        let peer_str = peer.to_string();
        let fallback_root = self.incoming_dir();
        let key = (peer, offer_id.to_owned());
        let existing_target = {
            let map = lock(&self.incoming_targets);
            map.get(&key).map(|t| (t.save_to.clone(), t.staging_dir.clone(), t.on_destination))
        };

        // 1. Resuming a transfer whose staging dir is already tracked and present.
        if let Some((save_to, Some(dir), on_destination)) = &existing_target {
            let dir_check = dir.clone();
            let safe = tokio::task::spawn_blocking(move || transfer::is_safe_staging_dir(&dir_check))
                .await
                .unwrap_or(false);
            if safe {
                if let Some(t) = lock(&self.incoming_targets).get_mut(&key) {
                    t.updated_at = std::time::Instant::now();
                }
                return Ok((
                    save_to.clone(),
                    transfer::IncomingStaging { dir: dir.clone(), on_destination: *on_destination },
                ));
            }
        }

        let preferred_save_to =
            existing_target.as_ref().map(|(s, _, _)| s.clone()).unwrap_or_else(|| self.downloads_dir());
        let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();

        // 2. Check preferred save folder and prior downloads_dirs without holding any mutex.
        let quick_match = {
            let preferred = preferred_save_to.clone();
            let priors_clone = priors.clone();
            let peer_s = peer_str.clone();
            let offer = offer_id.to_owned();
            tokio::task::spawn_blocking(move || {
                if !transfer::missing_mount_point(&preferred)
                    && transfer::is_real_staging_chain(
                        &preferred,
                        &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                    )
                {
                    let dir = preferred.join(transfer::INCOMING_STAGING_DIR).join(&peer_s).join(&offer);
                    return Some((preferred, transfer::IncomingStaging { dir, on_destination: true }));
                }
                for prior in &priors_clone {
                    if !transfer::missing_mount_point(prior)
                        && transfer::is_real_staging_chain(
                            prior,
                            &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                        )
                    {
                        let dir = prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_s).join(&offer);
                        return Some((
                            prior.clone(),
                            transfer::IncomingStaging { dir, on_destination: true },
                        ));
                    }
                }
                None
            })
            .await
            .map_err(std::io::Error::other)?
        };

        let (save_to, staging) = if let Some(found) = quick_match {
            found
        } else {
            // 2b. When no explicit per-transfer target is known (possible post-restart
            //     resume into a custom folder), probe remembered custom roots in
            //     parallel with all mutexes dropped and a single tight total deadline
            //     so an offline SMB/mapped drive never stalls transfers to Downloads.
            let candidates = if existing_target.is_some() {
                Vec::new()
            } else {
                self.snapshot_remembered_roots_to_probe(&preferred_save_to, &priors)
            };
            let mut remembered_match = None;
            if !candidates.is_empty() {
                let mut pending: std::collections::HashSet<std::path::PathBuf> =
                    candidates.iter().cloned().collect();
                let mut set = tokio::task::JoinSet::new();
                for root in candidates {
                    let Some(save_parent) = root.parent().map(std::path::Path::to_path_buf) else {
                        pending.remove(&root);
                        continue;
                    };
                    let root_for_probe = root.clone();
                    let peer_s = peer_str.clone();
                    let offer = offer_id.to_owned();
                    set.spawn_blocking(move || {
                        let found = !transfer::missing_mount_point(&save_parent)
                            && transfer::is_real_staging_chain(
                                &save_parent,
                                &[transfer::INCOMING_STAGING_DIR, &peer_s, &offer],
                            );
                        let hit = found.then(|| (save_parent, root_for_probe.join(&peer_s).join(&offer)));
                        (root_for_probe, hit)
                    });
                }
                let deadline = tokio::time::Instant::now() + REMEMBERED_ROOT_PROBE_TIMEOUT;
                while let Ok(Some(res)) = tokio::time::timeout_at(deadline, set.join_next()).await {
                    if let Ok((probed_root, hit)) = res {
                        pending.remove(&probed_root);
                        if let Some((rem_save, rem_dir)) = hit {
                            remembered_match = Some((
                                rem_save,
                                transfer::IncomingStaging { dir: rem_dir, on_destination: true },
                            ));
                            break;
                        }
                    }
                }
                if remembered_match.is_none() {
                    for stuck_root in pending {
                        tracing::debug!(
                            path = %stuck_root.display(),
                            "timed out probing remembered staging root; cooling down"
                        );
                        self.mark_staging_root_unresponsive(stuck_root);
                    }
                }
            }

            if let Some(found) = remembered_match {
                found
            } else {
                // 2c. Legacy fallback partial or brand-new transfer on `preferred_save_to`.
                let preferred = preferred_save_to.clone();
                let fallback = fallback_root.clone();
                let peer_s = peer_str.clone();
                let offer = offer_id.to_owned();
                tokio::task::spawn_blocking(move || -> std::io::Result<_> {
                    let legacy = fallback.join(&peer_s).join(&offer);
                    if transfer::is_real_staging_chain(&fallback, &[&peer_s, &offer]) {
                        Ok((preferred, transfer::IncomingStaging { dir: legacy, on_destination: false }))
                    } else {
                        let chosen =
                            transfer::choose_incoming_staging(&preferred, &fallback, &peer_s, &offer)?;
                        Ok((preferred, chosen))
                    }
                })
                .await
                .map_err(std::io::Error::other)??
            }
        };

        if staging.on_destination {
            let shared = self.clone();
            let root = save_to.join(transfer::INCOMING_STAGING_DIR);
            let _ = tokio::task::spawn_blocking(move || shared.remember_staging_root(root)).await;
        }

        let now = std::time::Instant::now();
        let mut map = lock(&self.incoming_targets);
        map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
        map.insert(
            key,
            IncomingTarget {
                save_to: save_to.clone(),
                staging_dir: Some(staging.dir.clone()),
                on_destination: staging.on_destination,
                updated_at: now,
            },
        );
        Ok((save_to, staging))
    }

    /// Synchronous helper (used by unit tests) resolving and creating the save
    /// folder and staging directory for `(peer, offer_id)` without holding any
    /// mutex across filesystem I/O.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn prepare_incoming_staging(
        &self,
        peer: DeviceId,
        offer_id: &str,
    ) -> std::io::Result<(std::path::PathBuf, transfer::IncomingStaging)> {
        let peer_str = peer.to_string();
        let fallback_root = self.incoming_dir();
        let key = (peer, offer_id.to_owned());
        let existing_target = {
            let map = lock(&self.incoming_targets);
            map.get(&key).map(|t| (t.save_to.clone(), t.staging_dir.clone(), t.on_destination))
        };

        // 1. Resuming a transfer whose staging dir is already tracked and present
        //    as a real (non-symlink/non-junction) directory.
        if let Some((save_to, Some(dir), on_destination)) = &existing_target
            && transfer::is_safe_staging_dir(dir)
        {
            if let Some(t) = lock(&self.incoming_targets).get_mut(&key) {
                t.updated_at = std::time::Instant::now();
            }
            return Ok((
                save_to.clone(),
                transfer::IncomingStaging { dir: dir.clone(), on_destination: *on_destination },
            ));
        }

        let preferred_save_to =
            existing_target.as_ref().map(|(s, _, _)| s.clone()).unwrap_or_else(|| self.downloads_dir());

        // 2. Resuming an existing partial folder on disk: preferred save folder,
        //    any earlier downloads_dir from this session, remembered custom roots,
        //    or legacy data_dir/incoming. Locks are dropped before any filesystem I/O.
        let preferred_existing =
            preferred_save_to.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(offer_id);
        let (save_to, staging) = if transfer::is_real_staging_chain(
            &preferred_save_to,
            &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
        ) {
            (preferred_save_to, transfer::IncomingStaging { dir: preferred_existing, on_destination: true })
        } else {
            let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();
            let prior_match = priors.iter().find_map(|prior| {
                (!transfer::missing_mount_point(prior)
                    && transfer::is_real_staging_chain(
                        prior,
                        &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
                    ))
                .then(|| {
                    (prior.clone(), prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(offer_id))
                })
            });
            if let Some((prior_save, prior_dir)) = prior_match {
                (prior_save, transfer::IncomingStaging { dir: prior_dir, on_destination: true })
            } else {
                let remembered = self.snapshot_remembered_roots_to_probe(&preferred_save_to, &priors);
                let remembered_match = remembered.iter().find_map(|root| {
                    let save_parent = root.parent()?;
                    (!transfer::missing_mount_point(save_parent)
                        && transfer::is_real_staging_chain(
                            save_parent,
                            &[transfer::INCOMING_STAGING_DIR, &peer_str, offer_id],
                        ))
                    .then(|| (save_parent.to_path_buf(), root.join(&peer_str).join(offer_id)))
                });
                if let Some((rem_save, rem_dir)) = remembered_match {
                    (rem_save, transfer::IncomingStaging { dir: rem_dir, on_destination: true })
                } else {
                    let legacy = fallback_root.join(&peer_str).join(offer_id);
                    if transfer::is_real_staging_chain(&fallback_root, &[&peer_str, offer_id]) {
                        (preferred_save_to, transfer::IncomingStaging { dir: legacy, on_destination: false })
                    } else {
                        // 3. Brand-new transfer: stage on the save folder's volume,
                        //    falling back to data_dir/incoming if not writable.
                        let chosen = transfer::choose_incoming_staging(
                            &preferred_save_to,
                            &fallback_root,
                            &peer_str,
                            offer_id,
                        )?;
                        (preferred_save_to, chosen)
                    }
                }
            }
        };

        if staging.on_destination {
            self.remember_staging_root(save_to.join(transfer::INCOMING_STAGING_DIR));
        }

        let now = std::time::Instant::now();
        let mut map = lock(&self.incoming_targets);
        map.retain(|_, t| now.duration_since(t.updated_at) < Duration::from_secs(24 * 60 * 60));
        map.insert(
            key,
            IncomingTarget {
                save_to: save_to.clone(),
                staging_dir: Some(staging.dir.clone()),
                on_destination: staging.on_destination,
                updated_at: now,
            },
        );
        Ok((save_to, staging))
    }

    pub(crate) fn clear_incoming_target(&self, peer: DeviceId, id: &str) {
        lock(&self.incoming_targets).remove(&(peer, id.to_owned()));
    }

    /// Removes any partial staging directory for `(peer, id)` across the
    /// tracked target, the current downloads folder, earlier downloads folders,
    /// remembered custom roots, and the legacy `data_dir/incoming` fallback.
    pub(crate) async fn remove_incoming_staging_for(&self, peer: DeviceId, id: &str) {
        let mut dirs: Vec<std::path::PathBuf> = Vec::new();
        if let Some(target) = lock(&self.incoming_targets).remove(&(peer, id.to_owned()))
            && let Some(dir) = target.staging_dir
        {
            dirs.push(dir);
        }
        let peer_str = peer.to_string();
        let downloads = self.downloads_dir();
        dirs.push(downloads.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(id));
        let priors: Vec<std::path::PathBuf> = lock(&self.prior_downloads_dirs).clone();
        for prior in &priors {
            dirs.push(prior.join(transfer::INCOMING_STAGING_DIR).join(&peer_str).join(id));
        }
        // Clean local fallback before remembered custom roots so an offline
        // remote share cannot delay removing a local partial.
        dirs.push(self.incoming_dir().join(&peer_str).join(id));
        for root in self.snapshot_remembered_roots_to_probe(&downloads, &priors) {
            dirs.push(root.join(&peer_str).join(id));
        }
        let handle = tokio::task::spawn_blocking(move || {
            for dir in dirs {
                if let Some(staging_root) = dir.parent().and_then(std::path::Path::parent)
                    && staging_root.file_name().is_some_and(|n| n == transfer::INCOMING_STAGING_DIR)
                    && let Some(save_parent) = staging_root.parent()
                    && transfer::missing_mount_point(save_parent)
                {
                    continue;
                }
                if transfer::is_safe_staging_dir(&dir) {
                    transfer::remove_incoming_staging(&dir);
                }
            }
        });
        let _ = tokio::time::timeout(STARTUP_CLEAN_TIMEOUT, handle).await;
    }

    fn staging_roots_file(&self) -> std::path::PathBuf {
        self.data_dir.join("incoming_roots.json")
    }

    fn write_staging_roots_atomic(&self, list: &[std::path::PathBuf]) {
        let path = self.staging_roots_file();
        let tmp = self.data_dir.join("incoming_roots.json.tmp");
        if let Ok(bytes) = serde_json::to_vec(list)
            && std::fs::write(&tmp, bytes).is_ok()
            && std::fs::rename(&tmp, &path).is_err()
        {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    pub(in crate::node) fn remember_staging_root(&self, root: std::path::PathBuf) {
        if !root.is_absolute()
            || !root.file_name().is_some_and(|n| n == transfer::INCOMING_STAGING_DIR)
            || root.parent().is_none()
        {
            return;
        }
        let _io_guard = lock(&self.staging_roots_io_lock);
        let snapshot: Option<Vec<std::path::PathBuf>> = {
            let mut roots = lock(&self.remembered_staging_roots);
            if roots.contains(&root) {
                None
            } else {
                if roots.len() >= MAX_REMEMBERED_STAGING_ROOTS
                    && let Some(old) = roots.iter().next().cloned()
                {
                    // Evict an arbitrary stale root to stay bounded.
                    roots.remove(&old);
                }
                roots.insert(root);
                Some(roots.iter().cloned().collect())
            }
        };
        if let Some(list) = snapshot {
            self.write_staging_roots_atomic(&list);
        }
    }

    pub(in crate::node) fn forget_staging_root(&self, root: &std::path::Path) {
        let _io_guard = lock(&self.staging_roots_io_lock);
        let snapshot: Option<Vec<std::path::PathBuf>> = {
            let mut roots = lock(&self.remembered_staging_roots);
            if roots.remove(root) { Some(roots.iter().cloned().collect()) } else { None }
        };
        if let Some(list) = snapshot {
            self.write_staging_roots_atomic(&list);
        }
    }

    pub(in crate::node) fn has_active_incoming_transfers(&self) -> bool {
        lock(&self.transfers)
            .values()
            .any(|ctrl| ctrl.direction == transfer::Direction::Incoming && ctrl.running)
    }
}
