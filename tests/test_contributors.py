"""贡献者目录的离线测试。所有网络请求都由测试替身接管。"""
import json
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "gui"))
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import QByteArray, QBuffer, QIODevice, Qt  # noqa: E402
from PySide6.QtGui import QImage  # noqa: E402
from PySide6.QtNetwork import QNetworkReply, QNetworkRequest  # noqa: E402

import app as ui  # noqa: E402
import contributor_panel as panel  # noqa: E402
from contributors import (  # noqa: E402
    MAX_RESPONSE, PROJECT_URL, REPOSITORY, api_url, has_next_page, parse_contributors,
)


def people(login="sample", user_id=1234, count=8):
    return json.dumps([{"id": user_id, "login": login, "contributions": count,
                        "html_url": "https://example.org", "avatar_url": "file:///local"}]).encode()


def picture(size=64):
    buffer = QBuffer()
    buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    image = QImage(size, size, QImage.Format.Format_RGB32)
    image.fill(Qt.GlobalColor.red)
    assert image.save(buffer, "PNG")
    return bytes(buffer.data().data())


class ContributorDataTests(unittest.TestCase):
    def test_profile_and_avatar_only_use_fixed_origins(self):
        contributor, = parse_contributors(people())
        self.assertEqual(contributor.contributions, 8)
        self.assertEqual(contributor.profile_url, "https://github.com/sample")
        self.assertEqual(contributor.avatar_url, "https://avatars.githubusercontent.com/u/1234?v=4&s=88")
        bot, = parse_contributors(people("demo-bot[bot]"))
        self.assertEqual(bot.profile_url, "https://github.com/apps/demo-bot")
        self.assertEqual(parse_contributors(b"[]"), [])

    def test_malformed_or_excessive_pages_do_not_replace_cached_data(self):
        for data in (b"{}", b"null", b"[false]", b"not json", b"\xff",
                     people("../a"), people("<b>"), people("a/b"), people(""),
                     people("a" * 40), people(user_id=True), people(user_id=0),
                     people(count=-1), people(count="2"), people(count=False),
                     json.dumps(json.loads(people()) * 2).encode(),
                     b" " * MAX_RESPONSE + b"[]"):
            with self.subTest(start=data[:40]):
                with self.assertRaises(ValueError):
                    parse_contributors(data)

    def test_readme_and_requests_target_this_repository(self):
        self.assertEqual(REPOSITORY, "SnowBall-Bqiu/github-desktop-zh")
        self.assertEqual(api_url(2, 12), f"https://api.github.com/repos/{REPOSITORY}/contributors?per_page=12&page=2")
        self.assertTrue(has_next_page('<https://example.org>; rel="next", <x>; rel="last"'))
        self.assertFalse(has_next_page('<https://example.org>; rel="prev"'))
        text = (ROOT / "README.md").read_text(encoding="utf-8")
        section = text.split("**免责声明**", 1)[1].split("\n---", 1)[0]
        self.assertIn(f"https://contrib.rocks/image?repo={REPOSITORY}", section)
        self.assertIn(f"{PROJECT_URL}/graphs/contributors", section)
        self.assertNotIn("avatars.githubusercontent.com/u/", section)


class ContributorPanelTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.qapp = ui.QApplication.instance() or ui.QApplication([])

    def setUp(self):
        self.view = panel.ContributorPanel()
        self.addCleanup(self.view.deleteLater)
        self.get = Mock()
        self.view._get = self.get

    def complete(self, data, link="", status=200):
        callback = self.get.call_args.args[1]
        callback(status, data, link)

    def test_only_entering_about_fetches_and_reentry_refreshes(self):
        with (patch.object(ui.App, "_auto_detect", return_value=False),
              patch.object(ui.App, "_load_copilot_prompt", return_value=True),
              patch.object(ui.App, "_detect_system_theme", return_value="light"),
              patch.object(panel.ContributorPanel, "_get") as get):
            window = ui.App()
            self.addCleanup(window.deleteLater)
            window._switch_page("汉化")
            get.assert_not_called()
            window._switch_page("关于")
            window._switch_page("关于")
            window.contributors.reload()
            self.assertEqual(get.call_count, 1)
            get.call_args.args[1](200, b"[]", "")
            window._switch_page("汉化")
            self.assertEqual(get.call_count, 1)
            window._switch_page("关于")
            self.assertEqual(get.call_count, 2)
            self.assertEqual(get.call_args.args[0], api_url(1, panel.PAGE_SIZE))

    def test_paginated_buttons_use_only_fixed_urls_and_ignore_stale_avatars(self):
        view = self.view
        view.reload()
        self.assertFalse(view.refresh.isEnabled())
        self.complete(people(), '<https://example.org/elsewhere>; rel="next"')
        self.assertTrue(view.next_page.isEnabled())
        self.assertFalse(view.previous.isEnabled())
        earlier_avatar = self.get.call_args.args[1]
        self.assertEqual(view.summary.text(), "第 1 页")
        self.assertEqual(view.buttons[1234].avatar.text(), "S")
        with patch.object(panel.webbrowser, "open") as visit:
            view.buttons[1234].click()
            visit.assert_called_once_with("https://github.com/sample")
        view.next_page.click()
        self.assertEqual(self.get.call_args.args[0], api_url(2, panel.PAGE_SIZE))
        self.complete(people("other", 321))
        self.assertTrue(view.previous.isEnabled())
        self.assertFalse(view.next_page.isEnabled())
        view.previous.click()
        self.complete(people())
        earlier_avatar(200, picture(), "")
        self.assertTrue(view.buttons[1234].avatar.pixmap().isNull())
        self.complete(picture())
        self.assertFalse(view.buttons[1234].avatar.pixmap().isNull())

    def test_refresh_uses_new_data_and_keeps_previous_content_if_offline(self):
        view = self.view
        view.reload()
        self.complete(people())
        self.complete(picture())
        view.refresh.click()
        self.complete(people(count=9))
        self.assertIn("9 次提交", view.buttons[1234].accessibleName())
        self.complete(b"no image", status=503)
        self.assertFalse(view.buttons[1234].avatar.pixmap().isNull())
        for status, data in ((0, b""), (200, b"bad json"), (429, b""), (403, b"")):
            view.refresh.click()
            self.complete(data, status=status)
            self.assertIn("上次加载", view.notice.text())
            self.assertIn(1234, view.buttons)
            self.assertEqual(view.refresh.text(), "重试")
            self.assertTrue(view.refresh.isEnabled())
        view.refresh.click()
        self.complete(b"", status=204)
        self.assertFalse(view.buttons)
        self.assertEqual(view.notice.text(), "暂无公开贡献者")
        self.assertTrue(view.next_page.isHidden())

    def test_failed_first_request_allows_retry_and_avatar_fallback(self):
        self.view.reload()
        self.complete(b"", status=429)
        self.assertIn("限制", self.view.notice.text())
        self.view.refresh.click()
        self.complete(people("a" * 39))
        button = self.view.buttons[1234]
        self.assertEqual(button.avatar.text(), "A")
        self.complete(b"invalid image")
        self.assertEqual(button.avatar.text(), "A")
        self.assertTrue(panel._round_avatar(picture(1025)).isNull())
        self.assertEqual(self.view.refresh.text(), "刷新")
        self.assertTrue(self.view.notice.isHidden())

    def test_request_is_bounded_has_no_credentials_and_does_not_follow_redirects(self):
        view = panel.ContributorPanel()
        self.addCleanup(view.deleteLater)
        with patch.object(panel, "QNetworkAccessManager") as managers:
            manager = managers.return_value
            reply = manager.get.return_value
            view.reload()
            request = manager.get.call_args.args[0]
            self.assertEqual(request.url().toString(), api_url(1, panel.PAGE_SIZE))
            self.assertFalse(request.hasRawHeader("Authorization"))
            self.assertEqual(request.transferTimeout(), 10000)
            self.assertEqual(request.attribute(QNetworkRequest.Attribute.RedirectPolicyAttribute),
                             QNetworkRequest.RedirectPolicy.ManualRedirectPolicy)
            reply.setReadBufferSize.assert_called_once_with(MAX_RESPONSE + 1)
            reply.bytesAvailable.return_value = MAX_RESPONSE + 1
            reply.readyRead.connect.call_args.args[0]()
            reply.abort.assert_called_once()
            reply.error.return_value = QNetworkReply.NetworkError.OperationCanceledError
            reply.attribute.return_value = 200
            reply.rawHeader.return_value = QByteArray()
            reply.finished.connect.call_args.args[0]()
            self.assertEqual(view.refresh.text(), "重试")
            self.assertTrue(view.refresh.isEnabled())
            reply.deleteLater.assert_called_once()


if __name__ == "__main__":
    unittest.main()
