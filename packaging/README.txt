dr and the Evidence Console
===========================

dr           the command-line tool
dr-console   the Evidence Console desktop app

Install
-------
Linux:    ./install-dr-console.sh
Windows:  powershell -ExecutionPolicy Bypass -File .\install-dr-console.ps1

Either script copies both programs into your own account and adds a menu
entry for the console. Neither needs administrator rights. On Windows the
script prints where dr.exe went; that folder is not put on your PATH. The programs also
run from this folder without installing.

Windows shows "Windows protected your PC" the first time, because the
programs are not code-signed. Choose "More info", then "Run anyway".

The Linux programs are built on Ubuntu 24.04 and need a C library (glibc) at
least as new as that system's, 2.39.

Programs some features need
---------------------------
These are not in this archive. Each feature says so when its program is
missing.

pdftotext, pdftoppm (poppler-utils)   reading free-copy PDFs and their figures
foldseek                              structure comparison (--structures)
Claude Code or the Codex CLI          reading papers with a signed-in model

Check a download
----------------
Each release lists SHA256SUMS. On Linux:  sha256sum -c --ignore-missing SHA256SUMS
On Windows:  Get-FileHash <file> -Algorithm SHA256

CHANGELOG.md says what changed in this version.
