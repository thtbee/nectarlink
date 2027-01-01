# Proofs of origin of 0.1.7 and 0.1.8

What `release.yml` attested about these two releases' `SHA256SUMS.txt`, as
`gh attestation download` gives it. GitHub lists it only under the name the
repository had when they were made, `thtbee/nectarlink`, so
`.github/scripts/check-sums.sh` checks these copies when it finds none under the
name it has now. They're signed: a changed one fails. Later releases need no
copy, and releases before 0.1.7 have no proof at all.
