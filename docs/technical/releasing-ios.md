# Releasing the iPhone app

The **iOS** workflow (`.github/workflows/ios.yml`) builds and tests the app on GitHub's
Macs. With an Apple Developer account and five secrets it also signs the app and sends it
to TestFlight. No Mac of your own is needed. Until the secrets are there, everything else
in the workflow works as usual and nothing fails.

On `main` and in pull requests it builds the core and the app and runs the unit tests. The
screen tests take more than two hours of Mac time, so they run on Sundays, on `feat/ios`, and
whenever you start the workflow by hand; sending to TestFlight always runs them first. On
Sundays the tests also run on iOS 26, the oldest one the app is for
(`.github/workflows/ios-26.yml`).

The signing steps haven't run with a real account yet. Correct this page when they have.

## Once: what Apple needs

1. **Account.** Enroll at developer.apple.com with your legal name. Everyone who downloads
   the app from the store sees that name.
2. **Your iPhone's number.** Under Devices in the developer portal, add each iPhone that
   should install the app over USB. On Windows, with iTunes from apple.com and
   [uv](https://docs.astral.sh/uv/):

   ```sh
   uv tool install --managed-python pymobiledevice3
   pymobiledevice3 usbmux list
   ```

3. **IDs.** Under Identifiers, make the App Group `group.app.nectarlink.shared`, then three
   App IDs, each with that group: `app.nectarlink`, `app.nectarlink.share` and
   `app.nectarlink.widgets`.
4. **App record.** In App Store Connect, create the app with the ID `app.nectarlink`.
   Without it Apple takes no upload.
5. **Key.** In App Store Connect, under Users and Access › Integrations, make a team key
   with the role **App Manager**. The `.p8` file can be downloaded once. Note its Key ID and
   the Issuer ID.
6. **Certificate.** In Git Bash on Windows, run `export MSYS_NO_PATHCONV=1` first.

   ```sh
   openssl genrsa -out dist.key 2048
   openssl req -new -key dist.key -out dist.csr -subj "/CN=NectarLink Distribution/C=XX"
   ```

   Upload `dist.csr` in the portal under Certificates, type **Apple Distribution**, and
   download `distribution.cer`. Get the **Worldwide Developer Relations G3** certificate
   from apple.com/certificateauthority too.

   ```sh
   openssl x509 -inform der -in distribution.cer -out dist.pem
   openssl x509 -inform der -in AppleWWDRCAG3.cer -out g3.pem
   openssl pkcs12 -export -legacy -inkey dist.key -in dist.pem -certfile g3.pem -out dist.p12
   ```

   Keep `dist.key` and `dist.p12` out of the repository, with a backup.

## Once: what GitHub needs

Make an environment named `testflight` (**Settings › Environments**), let only `main` use
it, and put these secrets in it:

| Secret | What |
|---|---|
| `IOS_CERT_P12` | `dist.p12`, base64 |
| `IOS_CERT_PASSWORD` | its password; a long one, it also encrypts the app for USB |
| `APPLE_API_KEY` | the `.p8` file, base64 |
| `APPLE_API_KEY_ID` | its Key ID |
| `APPLE_API_ISSUER` | the Issuer ID |

The last three have the names the Mac app's have in `release-signing`, but the key can be
another one. The certificate can't: the Mac app is signed with a Developer ID.

## Each build

Run the **iOS** workflow by hand with **testflight** on. It tests the app, builds the core
once more without the secrets, and then `ios/scripts/archive.sh`:

- archives the app and signs it with profiles Apple makes on the spot;
- sends it to TestFlight, as build `<run>.<attempt>` of the version in `Cargo.toml`;
- keeps the debug symbols and a copy to install over USB in the artifact
  `ios-usb-and-symbols`.

Inside testers get it without a review once Apple has processed it. Logs and artifacts of
this repository are public, so the job never prints the certificate's owner, and the copy
for USB, which lists the iPhones it runs on, is encrypted:

```sh
openssl enc -d -aes-256-cbc -pbkdf2 -iter 600000 -in NectarLink-usb.ipa.enc -out NectarLink.ipa
pymobiledevice3 apps install NectarLink.ipa
```

The iPhone needs Developer Mode for that (Settings › Privacy & Security). If the switch
isn't there, `pymobiledevice3 amfi reveal-developer-mode` shows it.
