#!/usr/bin/env python
"""
Fetch the pretrained TxGNN checkpoint (model.pt + config.pkl) into ./model_ckpt.

Google Drive is unreliable for scripted downloads (quota pages, virus-scan confirmation for
large files), so this tries both links the TxGNN authors published, in several ways, and if
all of that fails prints exact manual instructions.

    python get_checkpoint.py            # try automatically
    python get_checkpoint.py --file ~/Downloads/model_ckpt.zip   # you downloaded it by hand
"""
import argparse, glob, os, shutil, sys, zipfile, tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
DEST = os.path.join(HERE, "model_ckpt")
LINKS = [  # (label, drive id)
    ("TxGNN README checkpoint", "1fxTFkjo2jvmz9k6vesDbCeucQjGRojLj"),
    ("TxGNN reproduce/ checkpoint", "1BPHKejmUpERhLTY4negB4e6ZLmoE7dwq"),
]
NEEDED = ("model.pt", "config.pkl")

def have_ckpt():
    return all(os.path.getsize(os.path.join(DEST, n)) > 0 for n in NEEDED if os.path.exists(os.path.join(DEST, n))) \
        and all(os.path.exists(os.path.join(DEST, n)) for n in NEEDED)

def place_from(path):
    """Given a downloaded file/dir, find model.pt + config.pkl inside it and move them to DEST."""
    os.makedirs(DEST, exist_ok=True)
    work = path
    if os.path.isfile(path):
        if zipfile.is_zipfile(path):
            work = path + "_x"; zipfile.ZipFile(path).extractall(work)
        elif tarfile.is_tarfile(path):
            work = path + "_x"; tarfile.open(path).extractall(work)
        elif os.path.basename(path) in NEEDED:
            shutil.copy(path, os.path.join(DEST, os.path.basename(path))); return have_ckpt()
        else:
            print(f"  {path} is not a zip/tar and not model.pt/config.pkl"); return False
    found = {}
    for p in glob.glob(os.path.join(work, "**", "*"), recursive=True):
        b = os.path.basename(p)
        if b in NEEDED and b not in found:
            found[b] = p
    if len(found) < 2:
        # Some checkpoints ship several splits in subfolders; prefer one named like the complex_disease split
        print(f"  found inside download: {sorted(set(os.path.basename(p) for p in glob.glob(os.path.join(work,'**','*'),recursive=True)))[:30]}")
        return False
    for b, p in found.items():
        shutil.copy(p, os.path.join(DEST, b)); print(f"  placed {b}  <- {os.path.relpath(p, HERE)}")
    return have_ckpt()

def try_gdown(drive_id):
    try:
        import gdown
    except ImportError:
        print("  gdown not installed (pip install gdown)"); return None
    for url in (f"https://drive.google.com/uc?id={drive_id}&confirm=t",
                f"https://drive.google.com/file/d/{drive_id}/view"):
        try:
            out = gdown.download(url, os.path.join(HERE, f"ckpt_{drive_id}"), quiet=False, fuzzy=True)
            if out and os.path.getsize(out) > 1_000_000:  # anything smaller is an HTML error page
                return out
            if out and os.path.exists(out): os.remove(out)
        except Exception as e:
            print(f"  gdown failed on {url}: {e}")
    try:  # maybe it is a shared folder rather than a file
        out = gdown.download_folder(id=drive_id, output=os.path.join(HERE, f"ckpt_{drive_id}_dir"), quiet=False)
        if out: return os.path.join(HERE, f"ckpt_{drive_id}_dir")
    except Exception as e:
        print(f"  gdown folder mode failed: {e}")
    return None

def main():
    ap = argparse.ArgumentParser(); ap.add_argument("--file", help="a checkpoint zip/folder you downloaded manually")
    a = ap.parse_args()
    if have_ckpt():
        print(f"Checkpoint already present in {DEST}"); return
    if a.file:
        ok = place_from(os.path.expanduser(a.file)); print("OK" if ok else "Could not find model.pt + config.pkl in that file"); sys.exit(0 if ok else 1)
    for label, did in LINKS:
        print(f"Trying {label} (drive id {did}) ...")
        out = try_gdown(did)
        if out and place_from(out):
            print(f"\nCheckpoint ready in {DEST}"); return
    print("\n" + "=" * 70)
    print("Automatic download failed. Do it by hand (takes a minute):")
    for label, did in LINKS:
        print(f"  {label}:\n     https://drive.google.com/file/d/{did}/view")
    print("  1. Open one of the links in a browser, click Download (accept the 'can't scan for viruses' prompt).")
    print(f"  2. Then run:  python get_checkpoint.py --file ~/Downloads/<what-you-downloaded>")
    print(f"     (or just unzip it and put model.pt and config.pkl into {DEST}/)")
    print("=" * 70)
    sys.exit(1)

if __name__ == "__main__":
    main()
