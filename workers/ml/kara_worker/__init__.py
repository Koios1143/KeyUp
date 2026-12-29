"""ML worker: separation, lyrics recognition, forced alignment and melody."""

import os
import sys

__version__ = "0.1.0"
PROTOCOL = 1

if sys.platform == "darwin":
    # Read when torch is loaded: what the Apple GPU cannot do is computed on the processor.
    os.environ.setdefault("PYTORCH_ENABLE_MPS_FALLBACK", "1")
