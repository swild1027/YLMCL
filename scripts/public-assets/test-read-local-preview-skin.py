import hashlib
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

module = runpy.run_path(str(Path(__file__).with_name("read-local-preview-skin.py")))


class LocalSkinTest(unittest.TestCase):
    def test_only_reads_a_selected_verified_entry_without_writing_into_git(self):
        root = Path(__file__).resolve().parents[2]
        png = (root / "frontend/public/minecraft/steve.png").read_bytes()
        with TemporaryDirectory(prefix="ylmcl-local-preview-") as temp:
            base = Path(temp)
            jar = base / "selected.jar"
            with ZipFile(jar, "w") as archive:
                archive.writestr("assets/minecraft/textures/entity/player/wide/steve.png", png)
            original = jar.read_bytes()
            digest = hashlib.sha1(original).hexdigest()
            read = module["read_skin"]
            self.assertEqual(read(jar, "wide", "steve", digest), png)
            with self.assertRaises(ValueError):
                read(jar, "wide", "steve")
            with self.assertRaises(ValueError):
                read(jar, "wide", "../invalid", digest)
            destination = base / "preview.png"
            module["write_local"](destination, png)
            with self.assertRaises(FileExistsError):
                module["write_local"](destination, png)
            self.assertEqual(jar.read_bytes(), original)
            (base / ".git").mkdir()
            with self.assertRaises(ValueError):
                module["write_local"](base / "excluded.png", png)


if __name__ == "__main__":
    unittest.main()
