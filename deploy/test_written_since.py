"""python3 deploy/test_written_since.py"""
import json, os, pathlib, shutil, sqlite3, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).parent


def database(path, docs):
    c = sqlite3.connect(path)
    c.execute("PRAGMA journal_mode=WAL")
    c.execute("CREATE TABLE IF NOT EXISTS docs (collection, id, rev, changed_at, deleted, owner, body)")
    c.executemany("INSERT INTO docs VALUES (?,?,1,?,?,NULL,?)", [(k, i, at, gone, json.dumps(b)) for k, i, at, gone, b in docs])
    c.commit()
    return c


class WrittenSince(unittest.TestCase):
    def setUp(self):
        self.dir = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)
        before = [("tasks.tasks", "t1", 1, 0, {"title": "Outline"}), ("tasks.tasks", "t2", 1, 0, {"title": "Old"}), ("files.files", "f1", 1, 0, {"name": "a.png"}),
                  ("pages.pages", "p0", 1, 0, {"title": "Diary"}), ("pages.bodies", "p0", 1, 0, {"doc": 1})]
        after = [("tasks.tasks", "t1", 5, 0, {"title": "Outline, renamed"}), ("tasks.tasks", "t2", 6, 1, {}), ("files.files", "f1", 2, 0, {"name": "a.png", "unsure": True}),
                 ("pages.pages", "p1", 7, 0, {"title": "A new page"}), ("pages.pages", "p0", 1, 0, {"title": "Diary"}), ("pages.bodies", "p0", 8, 0, {"doc": 2}),
                 ("entities.entries", "e", 7, 0, {"title": "A new page"}), ("_meta", "m", 7, 0, {}), ("auth.sessions", "s", 7, 0, {})]
        database(self.dir / "old.db", before).close()
        # as a program that was killed leaves it: everything still in the -wal, nobody has it open
        c = database(self.dir / "live.db", after)
        for end in ("", "-wal"):
            shutil.copy(f"{self.dir}/live.db{end}", f"{self.dir}/new.db{end}")
        c.close()
        os.remove(self.dir / "live.db")

    def run_it(self):
        return subprocess.run([sys.executable, HERE / "written_since.py", self.dir / "old.db", self.dir / "new.db"], capture_output=True, text=True)

    def test_names_what_people_wrote_and_nothing_the_update_did(self):
        r = self.run_it()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([line.split(None, 3) for line in r.stdout.splitlines()], [
            ["changed", "tasks.tasks", "t1", "Outline, renamed"], ["deleted", "tasks.tasks", "t2", "Old"], ["new", "pages.pages", "p1", "A new page"], ["changed", "pages.bodies", "p0", "Diary"]])

    def test_leaves_the_folder_as_it_was(self):
        def seen():
            return {p.name: p.read_bytes() for p in self.dir.iterdir()}
        before = seen()
        self.run_it()
        self.assertEqual(seen(), before)

    def test_a_wrong_name_is_said_and_makes_no_file(self):
        os.remove(self.dir / "old.db")
        r = self.run_it()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("old.db", r.stderr)
        self.assertNotIn("Traceback", r.stderr)


if __name__ == "__main__":
    unittest.main()
