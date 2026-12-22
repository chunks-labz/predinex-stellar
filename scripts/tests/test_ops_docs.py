"""Regression tests for the operations documentation additions.

Covers the deployment verification checklist, key custody requirements,
dependency update cadence, and stuck settlement queue runbook.
"""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOCS = ROOT / 'docs'
INDEX = DOCS / 'README.md'

DOC_SECTIONS = {
    'DEPLOYMENT_VERIFICATION_CHECKLIST.md': (
        '1. Pre-deployment',
        '2. Deploy',
        '3. Post-deployment (immediately)',
        '4. Sign-off and monitoring',
    ),
    'KEY_CUSTODY_REQUIREMENTS.md': (
        'Scope of custody',
        'Mandatory requirements',
        'Confirmation checklist',
        'Loss or compromise',
    ),
    'DEPENDENCY_UPDATE_CADENCE.md': (
        'Sources covered',
        'Cadence',
        'Rules',
    ),
    'STUCK_SETTLEMENT_QUEUE_RUNBOOK.md': (
        '1. Detect and size the backlog',
        '2. Triage the cause',
        '3. Quarantine (stop the queue safely)',
        '4. Resolve the underlying cause',
        '5. Safe retry and drain',
        '6. Verify and close',
    ),
}


def anchor(text):
    return re.sub(r'[^a-z0-9 -]', '', text.lower()).strip().replace(' ', '-')


def anchors_of(path):
    content = path.read_text(encoding='utf-8')
    return {anchor(h) for h in re.findall(r'^#{1,6} (.+)$', content, re.MULTILINE)}


def links(content):
    return re.findall(r'\]\((?!https?://|#)([^)]+)\)', content)


class OpsDocsTests(unittest.TestCase):
    def test_all_new_docs_exist_with_required_sections(self):
        for name, sections in DOC_SECTIONS.items():
            doc = DOCS / name
            with self.subTest(doc=name):
                self.assertTrue(doc.exists(), f'missing doc: {doc}')
                headings = set(re.findall(r'^## (.+)$', doc.read_text(encoding='utf-8'), re.MULTILINE))
                for section in sections:
                    with self.subTest(doc=name, section=section):
                        self.assertIn(section, headings)

    def test_relative_links_point_to_existing_files(self):
        for name in DOC_SECTIONS:
            doc = DOCS / name
            for target in links(doc.read_text(encoding='utf-8')):
                path = (doc.parent / target.split('#', 1)[0]).resolve()
                with self.subTest(doc=name, link=target):
                    self.assertTrue(path.exists(), f'broken link in {name}: {target}')

    def test_fragment_links_resolve_to_headings(self):
        for name in DOC_SECTIONS:
            doc = DOCS / name
            for target in links(doc.read_text(encoding='utf-8')):
                if '#' not in target:
                    continue
                file_part, fragment = target.split('#', 1)
                path = (doc.parent / file_part).resolve()
                if not path.exists():
                    continue  # covered by test_relative_links_point_to_existing_files
                with self.subTest(doc=name, link=target):
                    self.assertIn(fragment, anchors_of(path), f'broken anchor in {name}: {target}')

    def test_referenced_scripts_exist(self):
        for name in DOC_SECTIONS:
            content = (DOCS / name).read_text(encoding='utf-8')
            for script in re.findall(r'`(?:\./)?(scripts/[A-Za-z0-9_./-]+)`', content):
                with self.subTest(doc=name, script=script):
                    self.assertTrue((ROOT / script).exists(), f'missing script in {name}: {script}')

    def test_index_links_all_new_docs(self):
        content = INDEX.read_text(encoding='utf-8')
        for name in DOC_SECTIONS:
            with self.subTest(doc=name):
                self.assertIn(f'./{name}', content)


if __name__ == '__main__':
    unittest.main()
