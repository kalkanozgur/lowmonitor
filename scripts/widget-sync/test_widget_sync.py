"""python -m unittest scripts/widget-sync/test_widget_sync.py"""
import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from widget_sync import parse_handoff  # noqa: E402

DOC = """# HANDOFF
## Devir
**Durum:** text
- not open
**Açık sorular**
- bold label
- **bold bullet** stays
## Durum
- not open
## Açık sorun
- **bir** `iki`
- [x] done
- [ ] open box
- [~] partial
- Yok
- (yok)
  - nested skipped
## Kısıtlar
- not open either
## Sıradaki adımlar
1. step one
"""


class ParseTest(unittest.TestCase):
    def test_open_sections_only(self):
        self.assertEqual(parse_handoff(DOC), ["bold label", "bold bullet stays", "bir iki", "open box", "partial", "step one"])


if __name__ == "__main__":
    unittest.main()
