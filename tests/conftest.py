"""Pick the implementation under test.

By default the suites test ``faster_uritemplate``. Set ``UT_IMPL=uritemplate``
to run the exact same suites against the original pure-Python package; this
is how the tests themselves are validated.
"""

import os
import sys

IMPL = os.environ.get("UT_IMPL", "faster_uritemplate")

if IMPL == "uritemplate":
    import uritemplate
    import uritemplate.api
    import uritemplate.orderedset
    import uritemplate.template
    import uritemplate.variable

    for sub in ("", ".api", ".orderedset", ".template", ".variable"):
        sys.modules["faster_uritemplate" + sub] = sys.modules["uritemplate" + sub]
elif IMPL != "faster_uritemplate":
    raise RuntimeError(f"unknown UT_IMPL={IMPL!r}")
