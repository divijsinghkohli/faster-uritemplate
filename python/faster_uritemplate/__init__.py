"""

faster_uritemplate
==================

RFC 6570 URI Templates, a Rust implementation with the same API as the
``uritemplate`` package (https://github.com/python-hyper/uritemplate).

    from faster_uritemplate import URITemplate, expand, partial, variables

"""

import sys

__title__ = "faster_uritemplate"
__license__ = "Modified BSD or Apache License, Version 2.0"

from faster_uritemplate._core import __version__
from faster_uritemplate import variable  # noqa: F401  (registers Operator)
from faster_uritemplate.api import URITemplate
from faster_uritemplate.api import expand
from faster_uritemplate.api import partial
from faster_uritemplate.api import variables

__version_info__ = tuple(int(i) for i in __version__.split(".") if i.isdigit())

__all__ = ("URITemplate", "expand", "partial", "variables", "patch")

_SUBMODULES = ("", ".api", ".orderedset", ".template", ".variable")


def patch() -> None:
    """Make ``import uritemplate`` load faster_uritemplate instead.

    Call this once at startup, before importing libraries that use
    ``uritemplate`` (google-api-python-client, PyGithub, ...), so that they
    pick up the Rust implementation without any change to their code.
    """
    import importlib

    for sub in _SUBMODULES:
        sys.modules["uritemplate" + sub] = importlib.import_module(
            "faster_uritemplate" + sub
        )
