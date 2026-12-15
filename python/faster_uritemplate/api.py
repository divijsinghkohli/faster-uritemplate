"""Public API: ``expand``, ``partial``, ``variables`` and ``URITemplate``.

All of them are implemented in Rust (``faster_uritemplate._core``).
"""

from faster_uritemplate._core import expand
from faster_uritemplate._core import partial
from faster_uritemplate._core import variables
from faster_uritemplate.orderedset import OrderedSet
from faster_uritemplate.template import URITemplate

__all__ = ("OrderedSet", "URITemplate", "expand", "partial", "variables")
