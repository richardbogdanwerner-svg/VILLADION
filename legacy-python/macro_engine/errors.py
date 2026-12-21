"""Exceptions for the macro engine."""


class MacroError(Exception):
    """Base class for macro errors."""


class MacroValidationError(MacroError):
    """The macro JSON is not valid."""


class MacroNotFoundError(MacroError):
    """The requested macro does not exist."""


class MacroImportError(MacroError):
    """A macro file could not be imported."""
