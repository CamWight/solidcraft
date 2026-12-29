//! A drawing can list the newest revision first in its revision tables (#38701):
//! `"revisions_newest_first": true`, saved only when it does. A drawing without it lists the oldest first, as before.
//! The last release doesn't know the key: it warns about the newer format, keeps the setting through a save and lists the
//! oldest first.
