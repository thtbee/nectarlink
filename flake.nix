{
  description = "NectarLink - Android and Linux PC working as one";

  # Builds of stable releases and recent nightlies, pushed by CI
  # (.github/workflows/cachix.yml): Nix asks once whether to use them.
  nixConfig = {
    extra-substituters = [ "https://nectarlink.cachix.org" ];
    extra-trusted-public-keys = [ "nectarlink.cachix.org-1:YG7lG+pV/KJHYYSPo5KInljxLHa335kGinnOLZd1zX4=" ];
  };

  inputs = {
    nixpkgs.url = "github:nixos/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, flake-utils }:
    let
      packageBuilder = system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          qtEnv = pkgs.qt6.env "qt6-env" [
            pkgs.qt6.qtbase
            pkgs.qt6.qtdeclarative
            pkgs.qt6.qtsvg
            pkgs.qt6.qtwayland
            pkgs.qt6.qtshadertools
            pkgs.qt6.qttools
          ];
        in pkgs.rustPlatform.buildRustPackage {
          pname = "nectarlink";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
          src = ./.;

          cargoLock = {
            lockFile = ./Cargo.lock;
          };

          nativeBuildInputs = with pkgs; [
            pkg-config
            cmake
            ninja
            qt6.wrapQtAppsHook
          ];

          dontUseCmakeConfigure = true;
          dontUseNinjaBuild = true;
          dontUseNinjaInstall = true;

          buildInputs = with pkgs; [
            qtEnv
            pkgs.qt6.qtbase
            pkgs.qt6.qtdeclarative
            pkgs.qt6.qtsvg
            pkgs.qt6.qtwayland
            pkgs.aws-lc
            pkgs.sqlite
            pkgs.libGL
            pkgs.vulkan-loader
            pkgs.libx11
            pkgs.libxkbcommon
            pkgs.ffmpeg_8
            pkgs.kdePackages.layer-shell-qt
          ];

          # Runtime helpers invoked via PATH: PulseAudio's tools (virtual mic, PC
          # audio stream, BT HFP, Deck audio), GStreamer (sharing the screen on
          # Wayland, and the webcam) with its plugins, and wl-clipboard.
          qtWrapperArgs = [
            "--prefix" "PATH" ":" (pkgs.lib.makeBinPath [
              pkgs.pulseaudio
              pkgs.gst_all_1.gstreamer
              pkgs.wl-clipboard
            ])
            "--prefix" "GST_PLUGIN_SYSTEM_PATH_1_0" ":" (pkgs.lib.makeSearchPathOutput "lib" "lib/gstreamer-1.0" [
              pkgs.gst_all_1.gstreamer
              pkgs.gst_all_1.gst-plugins-base
              pkgs.gst_all_1.gst-plugins-good
              pkgs.pipewire
            ])
          ];

          LRELEASE = "${qtEnv}/bin/lrelease";
          QT_PLUGIN_PATH = "${qtEnv}/lib/qt-6/plugins";
          QML2_IMPORT_PATH = "${qtEnv}/lib/qt-6/qml";

          preBuild = ''
            mkdir -p $TMPDIR/qt-wrap
            cat > $TMPDIR/qt-wrap/qt.conf <<EOF
[Paths]
Prefix = ${qtEnv}
Headers = include
Libraries = lib
Plugins = lib/qt-6/plugins
QmlImports = lib/qt-6/qml
EOF
            ln -s ${qtEnv}/bin/qmake $TMPDIR/qt-wrap/qmake
            export QMAKE="$TMPDIR/qt-wrap/qmake"
            export PATH="$TMPDIR/qt-wrap:$PATH"
          '';

          cargoBuildFlags = [
            "-p" "nectarlink-desktop"
            "-p" "nectarlink-cli"
            "-p" "nectarlink-mcp"
          ];

          doCheck = false;

          # These libraries are dlopen()ed, not linked, so fixup's
          # patchelf --shrink-rpath drops them as unused if they are added
          # earlier. Add them after fixup, on the real binary behind the Qt
          # wrapper. ffmpeg_8 here and in buildInputs: h264.rs knows
          # libavcodec 59-62, linux_video_codec.cpp dlopen()s the major of
          # the headers it was built with, and nixpkgs' default ffmpeg is 9
          # (libavcodec 63).
          postFixup = ''
            patchelf --add-rpath "${pkgs.lib.makeLibraryPath (with pkgs; [
              libGL
              vulkan-loader
              libx11
              libxkbcommon
              libxtst
              libxi
              libxrandr
              libxscrnsaver
              ffmpeg_8
              openh264
              lame
            ])}" $out/bin/.nectarlink-desktop-wrapped
          '';

          postInstall = ''
            # Translations
            mkdir -p $out/share/nectarlink
            for qm in target/*/*/nectarlink_*.qm target/*/nectarlink_*.qm; do
              if [ -f "$qm" ]; then
                cp -n "$qm" $out/share/nectarlink/ || true
              fi
            done

            # Desktop integration
            install -Dm644 desktop/packaging/linux/nectarlink.desktop $out/share/applications/nectarlink.desktop
            install -Dm644 desktop/packaging/linux/org.nectarlink.desktop.metainfo.xml $out/share/metainfo/org.nectarlink.desktop.metainfo.xml

            # The widget for KDE Plasma
            bash desktop/packaging/linux/install-plasma-widget.sh $out/share

            # Icons
            if [ -f assets/brand/icon.svg ]; then
              install -Dm644 assets/brand/icon.svg $out/share/icons/hicolor/scalable/apps/nectarlink.svg
              install -Dm644 assets/brand/icon.svg $out/share/pixmaps/nectarlink.svg
            fi
            if [ -f assets/brand/icon-512.png ]; then
              install -Dm644 assets/brand/icon-512.png $out/share/icons/hicolor/512x512/apps/nectarlink.png
              install -Dm644 assets/brand/icon-512.png $out/share/pixmaps/nectarlink.png
            fi
          '';

          meta = with pkgs.lib; {
            description = "Your Android phone and your PC, working as one";
            homepage = "https://github.com/offhive/nectarlink";
            license = licenses.gpl3Plus;
            maintainers = with maintainers; [ ];
            platforms = platforms.linux;
            mainProgram = "nectarlink-desktop";
          };
        };
    in
    (flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        qtEnv = pkgs.qt6.env "qt6-env" [
          pkgs.qt6.qtbase
          pkgs.qt6.qtdeclarative
          pkgs.qt6.qtsvg
          pkgs.qt6.qtwayland
          pkgs.qt6.qtshadertools
          pkgs.qt6.qttools
        ];
        # For the linker and for dlopen() in the dev shell. Exported in its
        # shellHook: an attribute there can't add to a variable that's set.
        devLibraries = pkgs.lib.makeLibraryPath (with pkgs; [
          qtEnv
          libGL
          vulkan-loader
          libx11
          libxkbcommon
          ffmpeg_8
        ]);
      in {
        packages.default = packageBuilder system;
        packages.nectarlink = packageBuilder system;

        apps.default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/nectarlink-desktop";
          meta.description = "NectarLink desktop application";
        };

        apps.cli = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/nectarlink";
          meta.description = "NectarLink command-line client";
        };

        devShells.default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            pkg-config
            cmake
            ninja
            rustc
            cargo
            rustfmt
            clippy
            rust-analyzer
            patchelf
            pulseaudio
          ];

          buildInputs = with pkgs; [
            qtEnv
            qt6.qtbase
            qt6.qtdeclarative
            qt6.qtsvg
            qt6.qtwayland
            aws-lc
            sqlite
            libGL
            vulkan-loader
            libx11
            libxkbcommon
            ffmpeg_8
            kdePackages.layer-shell-qt
          ];

          shellHook = ''
            export QT_WRAP_DIR=$(mktemp -d)
            cat > "$QT_WRAP_DIR/qt.conf" <<EOF
[Paths]
Prefix = ${qtEnv}
Headers = include
Libraries = lib
Plugins = lib/qt-6/plugins
QmlImports = lib/qt-6/qml
EOF
            ln -s "${qtEnv}/bin/qmake" "$QT_WRAP_DIR/qmake"
            export QMAKE="$QT_WRAP_DIR/qmake"
            export PATH="$QT_WRAP_DIR:$PATH"
            export LD_LIBRARY_PATH="${devLibraries}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            export LIBRARY_PATH="${devLibraries}''${LIBRARY_PATH:+:$LIBRARY_PATH}"
          '';

          LRELEASE = "${qtEnv}/bin/lrelease";
          QT_PLUGIN_PATH = "${qtEnv}/lib/qt-6/plugins";
          QML2_IMPORT_PATH = "${qtEnv}/lib/qt-6/qml";
        };
      })
    ) // {
      overlays.default = final: prev: {
        nectarlink = packageBuilder final.system;
      };
    };
}
