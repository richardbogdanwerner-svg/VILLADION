"""Base class for VILLADION pages.
"""

from __future__ import annotations

from TypeHints import Dict


class Page(object):
    def __init__(self, name: str) -> None:
        self.name = name

    def build(self) -> None:
        pass
