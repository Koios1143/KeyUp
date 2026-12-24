import os

# The program brings the Visual C++ runtime along; Python must be told before PyTorch loads.
if d := os.environ.get("KARAOKE_DLLS"):
    os.add_dll_directory(d)

from kara_worker.server import main  # noqa: E402

if __name__ == "__main__":
    main()
