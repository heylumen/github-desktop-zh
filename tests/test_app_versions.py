"""用离屏 Qt 和临时安装验证手动切换版本、写入保护和更新器隔离。"""
from importlib.util import find_spec
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "gui"))
from scripts import build_dictionary_manifest

if find_spec("PySide6") is not None:
    from PySide6.QtCore import QEvent, Qt
    from PySide6.QtTest import QTest

    import app as ui
else:
    ui = None


@unittest.skipIf(ui is None, "PySide6 is required for GUI checks")
class AppVersionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.qapp = ui.QApplication.instance() or ui.QApplication([])

    def setUp(self):
        work = ROOT / ".work"
        work.mkdir(exist_ok=True)
        temp = tempfile.TemporaryDirectory(prefix="app-version-test-", dir=work)
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.builtin = self.base / "dictionaries"
        for version in ("3.6.10", "4.0.1"):
            self.scripts(self.builtin / version, version, optional=version == "4.0.1")
        with mock.patch.object(build_dictionary_manifest, "DICTIONARIES", self.builtin):
            manifest = build_dictionary_manifest.build_manifest(build_dictionary_manifest.collect())
        (self.builtin / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")

        self.default = self.base / "GitHubDesktop"
        self.initial = self.scripts(self.default / "app-4.0.1" / "resources" / "app", "original", optional=True)
        (self.default / "Update.exe").write_bytes(b"default updater")
        self.portable = self.base / "Portable"
        env = {
            "COPILOT_HOME": str(self.base / "copilot"),
            "LOCALAPPDATA": str(self.base),
            "GITHUB_DESKTOP_ZH_LOCAL_DICT": str(self.base / "external"),
            "GITHUB_DESKTOP_ZH_LOG_DIR": str(self.base / "logs"),
        }
        self.updater = mock.Mock(wraps=ui.zhcore.set_auto_update_disabled)
        settings = mock.Mock()
        settings.value.return_value = ""
        self.question = mock.Mock(return_value=ui.QMessageBox.No)
        self.critical = mock.Mock()
        self.warning = mock.Mock()
        for patch in (
            mock.patch.dict(os.environ, env),
            mock.patch.object(ui, "QSettings", return_value=settings),
            mock.patch.object(ui.App, "_detect_system_theme", return_value="light"),
            mock.patch.object(ui.App, "_refresh_stylesheet"),
            mock.patch.object(ui.diagnostics, "get_logger"),
            mock.patch.object(ui.zhcore, "REPO_ROOT", str(self.base)),
            mock.patch.object(ui.zhcore, "set_auto_update_disabled", self.updater),
            mock.patch.object(ui.QMessageBox, "question", self.question),
            mock.patch.object(ui.QMessageBox, "critical", self.critical),
            mock.patch.object(ui.QMessageBox, "warning", self.warning),
        ):
            patch.start()
            self.addCleanup(patch.stop)
        self.window = ui.App()
        self.addCleanup(self.close_window)
        self.combo = self.window._version_combo
        self.chips = {button.text(): button for button in self.window._version_chip_group.buttons()}

    def close_window(self):
        if self.window._worker is not None:
            self.window._worker.wait(5000)
        self.qapp.processEvents()
        self.window.close()
        self.window.deleteLater()
        self.qapp.sendPostedEvents(self.window, QEvent.DeferredDelete)

    @staticmethod
    def scripts(folder, label, optional=False):
        folder.mkdir(parents=True, exist_ok=True)
        names = ("main.js", "renderer.js") + (("crash.js", "429.js") if optional else ())
        for name in names:
            (folder / name).write_bytes(label.encode())
        return folder

    def enter_path(self, version, package=None, *, finish=True):
        folder = self.scripts(self.portable / f"app-{version}" / "resources" / "app", "original")
        if package is not None:
            (folder / "package.json").write_text(json.dumps({"version": package}), encoding="utf-8")
        self.window.path_var.selectAll()
        self.window.path_var.insert(str(folder))
        if finish:
            QTest.keyClick(self.window.path_var, Qt.Key_Return)
        return folder

    @staticmethod
    def snapshot(folder):
        return {p.name: p.read_bytes() for p in folder.iterdir()}

    def wait_for_task(self, code):
        self.assertIsNotNone(self.window._worker)
        self.assertTrue(self.window._worker.wait(5000))
        self.qapp.processEvents()
        self.assertFalse(self.window._busy)
        result = self.window._last_result
        self.assertEqual(result.code, code, result.details)
        return result

    def test_manual_edits_select_version_before_and_after_pressing_enter(self):
        for version, package in (("3.6.10", None), ("4.0.1", None), ("custom", "3.6.10")):
            with self.subTest(version=version):
                expected = package or version
                self.enter_path(version, package, finish=False)
                self.assertEqual(self.combo.currentText(), expected)
                self.assertTrue(self.chips[expected].isChecked())
                QTest.keyClick(self.window.path_var, Qt.Key_Return)
                self.assertEqual(self.combo.currentText(), expected)
                self.assertTrue(self.window.btn_apply.isEnabled())
        self.updater.assert_not_called()

    def test_missing_version_clears_previous_release_chip_and_selection(self):
        for version in ("4.0.1-beta.2", "4.0.2"):
            with self.subTest(version=version):
                self.enter_path(version, finish=False)
                self.assertEqual(self.combo.currentIndex(), -1)
                self.assertFalse(any(chip.isChecked() for chip in self.chips.values()))
                self.assertIn(version, self.window._version_hint.text())
                QTest.keyClick(self.window.path_var, Qt.Key_Return)
                self.assertFalse(self.window.btn_apply.isEnabled())
                self.chips["4.0.1"].click()
                self.assertFalse(self.window.btn_apply.isEnabled())
        self.updater.assert_not_called()

    def test_wrong_chip_stays_blocked_when_controls_are_reenabled(self):
        folder = self.enter_path("3.6.10")
        before = self.snapshot(folder)
        self.chips["4.0.1"].click()
        self.assertFalse(self.window.btn_apply.isEnabled())
        self.window._set_busy(True)
        self.window._set_busy(False)
        self.assertFalse(self.window.btn_apply.isEnabled())
        self.window._on_apply()
        self.critical.assert_called_once()
        self.question.assert_not_called()
        self.assertIsNone(self.window._worker)
        self.assertEqual(self.snapshot(folder), before)
        self.chips["3.6.10"].click()
        self.assertTrue(self.window.btn_apply.isEnabled())

    def test_browse_and_auto_detect_recheck_same_path_and_conflicting_package(self):
        folder = self.enter_path("4.0.1", package="3.6.10")
        before = self.snapshot(folder)
        self.assertEqual(self.combo.currentIndex(), -1)
        self.assertFalse(any(chip.isChecked() for chip in self.chips.values()))
        self.assertIn("不一致", self.window._version_hint.text())
        for version in ("3.6.10", "4.0.1"):
            self.chips[version].click()
            self.assertFalse(self.window.btn_apply.isEnabled())
            self.window._on_apply()
            self.assertIsNone(self.window._worker)
            self.assertEqual(self.snapshot(folder), before)
        self.question.assert_not_called()
        self.window._refresh_versions(select="3.6.10")
        self.assertEqual(self.combo.currentIndex(), -1)
        self.assertFalse(self.window.btn_apply.isEnabled())
        (folder / "package.json").write_bytes(b'{"version":"4.0.1"}')
        with mock.patch.object(ui.QFileDialog, "getExistingDirectory", return_value=str(folder)):
            self.window.btn_browse.click()
        self.assertEqual(self.combo.currentText(), "4.0.1")
        self.assertTrue(self.window.btn_apply.isEnabled())
        self.combo.setCurrentText("3.6.10")
        with mock.patch.object(ui.zhcore, "locate", return_value=str(folder)):
            self.window.btn_detect.click()
        self.assertEqual(self.combo.currentText(), "4.0.1")
        self.assertTrue(self.window.btn_apply.isEnabled())
        self.updater.assert_not_called()

    def test_startup_apply_and_restore_without_dictionary_never_change_updater(self):
        self.assertEqual(Path(self.window.path_var.text()), self.initial)
        before = self.snapshot(self.initial)
        self.updater.assert_not_called()
        self.window.btn_apply.click()
        self.assertTrue(self.wait_for_task("applied").ok)
        for filename in before:
            self.assertEqual((self.initial / filename).read_bytes(), b"4.0.1")
        self.question.assert_not_called()
        self.updater.assert_not_called()
        with mock.patch.object(ui.zhcore, "list_versions", return_value=[]):
            self.window._refresh_versions()
            self.assertEqual(self.combo.currentIndex(), -1)
            self.assertFalse(self.window.btn_apply.isEnabled())
            self.assertTrue(self.window.btn_restore.isEnabled())
            self.question.return_value = ui.QMessageBox.Yes
            self.window.btn_restore.click()
            self.assertTrue(self.wait_for_task("restored").ok)
            self.assertFalse(self.window.btn_apply.isEnabled())
        self.assertEqual(self.snapshot(self.initial), before)
        self.assertEqual((self.default / "Update.exe").read_bytes(), b"default updater")
        self.updater.assert_not_called()

    def test_unknown_client_requires_explicit_confirmation_before_writing(self):
        folder = self.enter_path("custom")
        before = self.snapshot(folder)
        self.chips["3.6.10"].click()
        self.assertTrue(self.window.btn_apply.isEnabled())
        self.window.btn_apply.click()
        self.question.assert_called_once()
        self.assertEqual(self.question.call_args.args[-1], ui.QMessageBox.No)
        self.assertIsNone(self.window._worker)
        self.assertEqual(self.snapshot(folder), before)
        self.question.return_value = ui.QMessageBox.Yes
        self.window.btn_apply.click()
        self.assertTrue(self.wait_for_task("applied").ok)
        self.assertEqual(self.question.call_count, 2)
        self.assertEqual((folder / "main.js").read_bytes(), b"3.6.10")
        self.updater.assert_not_called()

    def test_unknown_confirmation_cannot_override_a_newly_identified_mismatch(self):
        folder = self.enter_path("custom")
        self.chips["3.6.10"].click()
        before = self.snapshot(folder)
        before["package.json"] = b'{"version":"4.0.1"}'

        def confirm_after_client_change(*_args):
            # 用户确认期间，另一个程序写入了可识别的版本元数据。
            (folder / "package.json").write_bytes(before["package.json"])
            return ui.QMessageBox.Yes

        self.question.side_effect = confirm_after_client_change
        self.window.btn_apply.click()
        self.question.assert_called_once()
        self.assertFalse(self.wait_for_task("version_mismatch").ok)
        self.critical.assert_called_once()
        self.assertEqual(self.snapshot(folder), before)
        self.updater.assert_not_called()

    def test_package_changed_after_selection_is_rechecked_before_apply(self):
        folder = self.enter_path("4.0.1")
        self.assertTrue(self.window.btn_apply.isEnabled())
        (folder / "package.json").write_bytes(b'{"version":"3.6.10"}')
        before = self.snapshot(folder)
        self.window.btn_apply.click()
        self.critical.assert_called_once()
        self.question.assert_not_called()
        self.assertIn("不一致", self.window._version_hint.text())
        self.assertEqual(self.combo.currentIndex(), -1)
        self.assertFalse(self.window.btn_apply.isEnabled())
        self.assertIsNone(self.window._worker)
        self.assertEqual(self.snapshot(folder), before)
        self.updater.assert_not_called()

    def test_invalid_builtin_script_blocks_writes_and_reports_failure(self):
        before = self.snapshot(self.initial)
        for data, code in ((b"", "dictionary_incomplete"), (b"4.0.2", "dictionary_mismatch")):
            with self.subTest(code=code):
                self.critical.reset_mock()
                (self.builtin / "4.0.1" / "renderer.js").write_bytes(data)
                self.window.btn_apply.click()
                self.assertFalse(self.wait_for_task(code).ok)
                self.critical.assert_called_once()
                self.assertEqual(self.window.statusBar().currentMessage(), "操作失败")
                messages = [self.window.log.item(i).text() for i in range(self.window.log.count())]
                self.assertTrue(any("错误" in message for message in messages))
                self.assertFalse(any("应用完成" in message for message in messages))
                self.assertEqual(self.snapshot(self.initial), before)
        self.updater.assert_not_called()

    def test_only_clicking_switch_can_rename_selected_install_updater(self):
        self.portable.mkdir()
        updater = self.portable / "Update.exe"
        disabled = self.portable / "Update.exe.disabled"
        disabled.write_bytes(b"portable updater")
        folder = self.enter_path("3.6.10")
        switch = self.window.sw_disable_update
        self.assertTrue(switch.isChecked())
        self.updater.assert_not_called()
        switch.click()
        self.updater.assert_called_once()
        self.assertEqual(self.updater.call_args.args, (False, str(folder)))
        self.assertEqual(updater.read_bytes(), b"portable updater")
        self.assertFalse(disabled.exists())
        self.assertFalse(switch.isChecked())
        switch.click()
        self.assertEqual(self.updater.call_count, 2)
        self.assertEqual(self.updater.call_args.args, (True, str(folder)))
        self.assertEqual(disabled.read_bytes(), b"portable updater")
        self.assertFalse(updater.exists())
        self.assertEqual((self.default / "Update.exe").read_bytes(), b"default updater")
        self.warning.assert_not_called()

    def test_clearing_the_path_does_not_target_the_default_install(self):
        self.assertTrue(self.window.sw_disable_update.isEnabled())
        self.window.path_var.selectAll()
        QTest.keyClick(self.window.path_var, Qt.Key_Backspace)
        QTest.keyClick(self.window.path_var, Qt.Key_Return)
        self.assertEqual(self.window.path_var.text(), "")
        self.assertFalse(self.window.btn_apply.isEnabled())
        self.assertFalse(self.window.sw_disable_update.isEnabled())
        self.window.sw_disable_update.click()
        self.window._on_toggle_disable_update(True)
        self.updater.assert_not_called()
        self.assertEqual((self.default / "Update.exe").read_bytes(), b"default updater")

    def test_failed_manual_update_toggle_reverts_switch(self):
        self.updater.return_value = ui.zhcore.OperationResult(False, "update_failed", "文件被占用")
        self.window.sw_disable_update.click()
        self.updater.assert_called_once()
        self.warning.assert_called_once()
        self.assertFalse(self.window.sw_disable_update.isChecked())
        self.assertEqual((self.default / "Update.exe").read_bytes(), b"default updater")


if __name__ == "__main__":
    unittest.main()
