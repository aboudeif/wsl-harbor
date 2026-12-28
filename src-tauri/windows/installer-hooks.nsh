; WSL Harbor NSIS installer hooks.
;
; Tauri's NSIS template writes ProductName, FileDescription,
; LegalCopyright and version keys, but no CompanyName, so the installer
; file properties showed an empty publisher. Add the publisher (matching
; bundle.publisher in tauri.conf.json) and the project homepage here.
; The release workflow verifies these fields on the built installer.
VIAddVersionKey "CompanyName" "Abdullah (aboudeif)"
VIAddVersionKey "Comments" "https://github.com/aboudeif/wsl-harbor"
