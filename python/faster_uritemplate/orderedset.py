"""``OrderedSet``: a set that remembers insertion order.

Storage and core methods are implemented in Rust. The
``collections.abc.MutableSet`` mixins (``|``, ``&``, ``-``, ``remove``,
``clear``, comparisons, ...) come from the standard library, as upstream.
"""

import collections.abc

from faster_uritemplate._core import OrderedSetBase


class OrderedSet(OrderedSetBase, collections.abc.MutableSet):
    """A set that remembers the order in which items were added."""

    __slots__ = ()
    __hash__ = None  # type: ignore[assignment]

    def __ne__(self, other: object) -> bool:
        return not self == other

    # The Rust base class defines rich comparison, which would hide the
    # MutableSet mixins; restore them explicitly.
    __le__ = collections.abc.Set.__le__
    __lt__ = collections.abc.Set.__lt__
    __ge__ = collections.abc.Set.__ge__
    __gt__ = collections.abc.Set.__gt__


__all__ = ("OrderedSet",)
