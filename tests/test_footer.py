import re
import unittest

from ba_dashboard import VERIFIED_BUILD, footer_html, render


class Footer(unittest.TestCase):
    def test_the_board_restores_prominent_cards_without_expanding_its_other_links(self):
        for site in (False, True):
            board = footer_html(site=site)
            self.assertIn('sitefoot sf-compact', board)
            self.assertIn('<details class="sf-support">', board)
            self.assertIn('data-theme-set="auto"', board)
            self.assertIn('data-changelog', board)
            self.assertIn('data-sf-feedback', board)
            self.assertIn('data-vote-card hidden', board)
            self.assertIn('sf-cards', board)
            self.assertIn('sf-card-head', board)
            self.assertIn('class="sf-cta sf-fill" data-community-open', board)
            self.assertIn('class="sf-cta sf-line"', board)
            self.assertEqual(board.count('Donate via PayPal'), 1)
            self.assertIn('<summary data-tt="foot.follow">Follow</summary>', board)
            self.assertNotIn('sf-rule', board)
            for label in ('Donate via PayPal', 'YouTube', 'Discord', 'Source code', 'Game link mod'):
                self.assertIn(label, board)
        landing = footer_html(landing=True, site=True)
        self.assertIn('sf-rule', landing)
        self.assertIn('sf-cards', landing)
        self.assertNotIn('sf-compact', landing)
        self.assertNotIn('sf-support', landing)

    def test_only_the_site_carries_the_legal_links(self):
        site = footer_html(site=True)
        self.assertIn('href="impressum.html"', site)
        self.assertIn('href="privacy.html"', site)
        self.assertIn('href="supporters.html"', site)
        for name, markup in (("board", footer_html()), ("landing", footer_html(landing=True))):
            with self.subTest(name):
                self.assertNotIn('href="impressum.html"', markup)
                self.assertNotIn('href="privacy.html"', markup)
                self.assertNotIn('href="supporters.html"', markup)
                self.assertNotIn("bigcopilot.com/impressum", markup)

    def test_a_cli_page_names_neither_legal_page(self):
        page = render(None)
        self.assertNotIn("impressum.html", page)
        self.assertNotIn("privacy.html", page)

    def test_the_two_homes_do_not_share_an_id(self):
        landing = set(re.findall(r'id="([^"]+)"', footer_html(landing=True, site=True)))
        board = set(re.findall(r'id="([^"]+)"', footer_html(site=True)))
        self.assertEqual(landing & board, set())
        self.assertNotIn("helpLink", landing)
        self.assertIn("footBuild", board)

    def test_only_the_cli_page_names_the_save_in_its_footer(self):
        self.assertIn('id="footFile"', footer_html())
        self.assertNotIn('id="footFile"', footer_html(site=True))
        self.assertNotIn('id="footFile"', footer_html(landing=True, site=True))

    def test_the_vote_card_ships_hidden(self):
        for name, markup in (("board", footer_html()), ("landing", footer_html(landing=True))):
            with self.subTest(name):
                card = re.search(r'<div class="sf-card" data-vote-card([^>]*)>', markup)
                self.assertIsNotNone(card)
                self.assertRegex(card.group(1), r"(?:^|\s)hidden(?:\s|$)")

    def test_only_the_site_offers_the_bug_report_form(self):
        for name, markup in (("site board", footer_html(site=True)), ("site landing", footer_html(landing=True, site=True))):
            with self.subTest(name):
                self.assertEqual(markup.count("data-bug-report"), 1)
                self.assertIn("data-sf-feedback", markup)
        for name, markup in (("cli", footer_html()), ("cli page", render(None))):
            with self.subTest(name):
                self.assertNotIn('data-tt="foot.report"', markup)
                self.assertIn("data-sf-feedback", markup)
        self.assertNotIn("data-bug-report", footer_html())

    def test_the_landing_states_the_build_it_was_checked_on(self):
        self.assertIn(f'data-foot-build="{VERIFIED_BUILD}"', footer_html(landing=True, site=True))
