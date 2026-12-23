#!/usr/bin/env python3
"""written_since.py <copy saved before the update.db> <madar.db>
Lists what people wrote after an update, because it is lost when you go back (README, "Go back"). Stop Madar first.
It reads copies in a private temporary folder: beside the database it must leave nothing, not even SQLite's own files."""
import json, os, shutil, sqlite3, sys, tempfile

# collections people do not write into: Nuah's own notes, indexes, marks of who heard what, sign-ins
NOT_WRITTEN = {"_meta", "_cursors", "_refs", "_idem", "auth.sessions", "files.uses", "entities.entries", "entities.links"}
# what the update itself adds to a document
ADDED = {"files.files": {"unsure"}}


def rows(path):
    with tempfile.TemporaryDirectory() as d:
        shutil.copyfile(path, f"{d}/copy.db")
        if os.path.exists(f"{path}-wal"):
            shutil.copyfile(f"{path}-wal", f"{d}/copy.db-wal")
        c = sqlite3.connect(f"{d}/copy.db")
        try:
            return {(k, i): (bool(gone), json.loads(b), at) for k, i, gone, b, at in c.execute("SELECT collection,id,deleted,body,changed_at FROM docs")}
        finally:
            c.close()


def since(before, after):
    a, b, out = rows(before), rows(after), []
    for (kind, id), (gone, body, at) in sorted(b.items(), key=lambda x: x[1][2]):
        if kind in NOT_WRITTEN:
            continue
        def plain(doc):
            return {k: v for k, v in doc.items() if k not in ADDED.get(kind, ())}
        was = a.get((kind, id))
        if was is None:
            what = None if gone else "new"
        elif was[0] != gone:
            what = "deleted" if gone else "back"
        else:
            what = "changed" if not gone and plain(was[1]) != plain(body) else None
        if what:
            say = was[1] if gone else body
            if kind == "pages.bodies":  # the text of a page is kept apart from its title
                say = (b.get(("pages.pages", id)) or a.get(("pages.pages", id)) or (0, say))[1]
            name = next((say[f] for f in ("title", "name", "username", "body", "op", "kind") if isinstance(say.get(f), str)), "")
            out.append({"what": what, "collection": kind, "id": id, "name": name[:80], "at": at})
    # never expected: a document that is not even marked as deleted
    out += [{"what": "LOST", "collection": k, "id": i, "name": "", "at": 0} for k, i in a if (k, i) not in b and k not in NOT_WRITTEN]
    return out


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    try:
        found = since(*sys.argv[1:])
    except (OSError, sqlite3.Error) as e:
        sys.exit(f"cannot read it: {e}")
    for x in found:
        print(f'{x["what"]:8} {x["collection"]:22} {x["id"]}  {x["name"]}')
