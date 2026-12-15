"""``URITemplate``, implemented in Rust."""

import re

from faster_uritemplate._core import URITemplate

# Kept for compatibility with code that imports it from uritemplate.template.
template_re = re.compile("{([^}]+)}")

__all__ = ("URITemplate", "template_re")
