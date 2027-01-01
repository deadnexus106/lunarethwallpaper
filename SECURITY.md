# Security

## Verify and report

Only download Lunareth from the official GitHub releases or the corresponding
GitHub Actions run. Check `Get-FileHash -Algorithm SHA256 .\Lunareth-Setup.exe`
against the run's `SHA256SUMS.txt`. A checksum confirms file identity, not safety.
The Windows workflow also attaches the individual daemon and Studio binaries
and a build manifest for independent review.

If an antivirus flags a build, stop using that build and keep antivirus
protections enabled. Report the exact SHA-256, detection name, release/run,
and applicable details through GitHub Issues (without private information).
Submit the actual flagged file for review by the specific security vendor.
Microsoft's [software developer submission portal](https://www.microsoft.com/en-us/wdsi/filesubmission)
and [VirusTotal's false-positive guidance](https://docs.virustotal.com/docs/false-positive)
describe how to request review. Do not assume a warning is a false positive.

## Expected behavior

Lunareth is a per-user wallpaper application. Setup installs the Studio and
daemon in LocalAppData, backs up the app's configuration, and provides an
optional Windows startup entry. Studio and daemon communicate through a local
named pipe. The update checker reads official GitHub release metadata and checksum text.
The user explicitly chooses to download the installer and separately chooses
to open normal Windows Setup. The installer and checksum must refer to the same official release tag.
The verified download is marked with its internet origin before the final
executable name is exposed, and reverified and marked again before opening
through the Windows shell. No silent
installation, security exclusions, elevated system memory cleaning or
Discord-supplied executables are used.

Releases are not currently Authenticode-signed. A source review, matching hash,
or successful CI run is not a substitute for malware analysis. A trusted
publisher signature is a future distribution improvement.

## Release review gate

A version tag builds a new candidate and creates a draft release, not a
published update. The draft contains the installer, checksum and build manifest.
The matching Actions run contains separately reviewable Studio and daemon
executables. CI checks that the installer hash, source revision and run ID
match the manifest. It refuses to overwrite assets of an existing release.

Before publishing the draft, verify the exact candidate's three executable
hashes against its build manifest, complete runtime and upgrade checks, and
resolve any antivirus findings through the detecting vendors. Earlier build
verdicts do not establish the safety of a newly compiled candidate. Do not
publish unreviewed assets or replace previously reviewed assets. The automatic
updater will only see the release after a maintainer deliberately publishes it.
