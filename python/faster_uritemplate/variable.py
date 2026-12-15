"""``URIVariable``, ``Operator`` and the value helpers.

The logic is implemented in Rust (``faster_uritemplate._core``). ``Operator``
is declared here as a real ``enum.Enum``, so it behaves like upstream's
(iteration, ``Operator("+")``, ``.name``, ``.value``), with its methods
delegating to Rust.
"""

import enum
import string
import typing as t

from faster_uritemplate import _core
from faster_uritemplate._core import URIVariable
from faster_uritemplate._core import _encode
from faster_uritemplate._core import dict_test
from faster_uritemplate._core import is_list_of_tuples
from faster_uritemplate._core import list_test
from faster_uritemplate._core import quote

ScalarVariableValue = t.Union[int, float, complex, str, None]
VariableValue = t.Union[
    t.Sequence[ScalarVariableValue],
    t.List[ScalarVariableValue],
    t.Mapping[str, ScalarVariableValue],
    t.Tuple[str, ScalarVariableValue],
    ScalarVariableValue,
]
VariableValueDict = t.Dict[str, VariableValue]

_UNRESERVED_CHARACTERS: t.Final[str] = f"{string.ascii_letters}{string.digits}~-_."
_GEN_DELIMS: t.Final[str] = ":/?#[]@"
_SUB_DELIMS: t.Final[str] = "!$&'()*+,;="
_RESERVED_CHARACTERS: t.Final[str] = f"{_GEN_DELIMS}{_SUB_DELIMS}"


class Operator(enum.Enum):
    default = ""
    reserved = "+"
    fragment = "#"
    label_with_dot_prefix = "."
    path_segment = "/"
    path_style_parameter = ";"
    form_style_query = "?"
    form_style_query_continuation = "&"
    reserved_eq = "="
    reserved_comma = ","
    reserved_bang = "!"
    reserved_at = "@"
    reserved_pipe = "|"

    def reserved_characters(self) -> str:
        return _core.op_reserved_characters(self.value)

    def expansion_separator(self) -> str:
        return _core.op_expansion_separator(self.value)

    def variable_prefix(self) -> str:
        return _core.op_variable_prefix(self.value)

    def _always_quote(self, value: str) -> str:
        return _core.op_quote("", value)

    def _only_quote_unquoted_characters(self, value: str) -> str:
        return _core.op_quote("+", value)

    def quote(self, value: t.Any) -> str:
        return _core.op_quote(self.value, value)

    @staticmethod
    def from_string(s: str) -> "Operator":
        return Operator(_core.op_from_string(s))


_operators: t.Final[t.Dict[str, Operator]] = {
    op.value: op for op in Operator if op is not Operator.default
}

__all__ = (
    "Operator",
    "URIVariable",
    "VariableValue",
    "VariableValueDict",
    "ScalarVariableValue",
    "dict_test",
    "is_list_of_tuples",
    "list_test",
    "quote",
)
