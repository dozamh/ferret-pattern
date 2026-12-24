# Builds the Ferret Capture window into "capture/Ferret Capture", where Ferret Pattern finds it.
# Needs 64-bit Python 3.12 and: python -m pip install -r requirements.txt
Set-Location $PSScriptRoot
python -m PyInstaller FerretCapture.spec --noconfirm --distpath . --workpath ../target/capture-build
