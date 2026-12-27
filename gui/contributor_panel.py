"""关于页贡献者目录。进入页面时异步读取 GitHub，关闭窗口后不留缓存。"""
from __future__ import annotations

from functools import partial
import webbrowser

from PySide6.QtCore import QBuffer, QIODevice, QRectF, QSize, Qt, QUrl
from PySide6.QtGui import QImageReader, QPainter, QPainterPath, QPixmap
from PySide6.QtNetwork import QNetworkAccessManager, QNetworkReply, QNetworkRequest
from PySide6.QtWidgets import (
    QFrame, QGridLayout, QHBoxLayout, QLabel, QPushButton, QSizePolicy, QVBoxLayout,
)

from contributors import (
    HEADERS, MAX_RESPONSE, PROJECT_URL, Contributor, api_url, has_next_page,
    parse_contributors,
)

PAGE_SIZE = 12
AVATAR_SIZE = 40


def _round_avatar(data: bytes) -> QPixmap:
    """限制图片类型、尺寸和解码大小。无效的头像保留账号首字母。"""
    buffer = QBuffer()
    buffer.setData(data)
    buffer.open(QIODevice.OpenModeFlag.ReadOnly)
    reader = QImageReader(buffer)
    if bytes(reader.format().data()) not in (b"jpeg", b"png", b"webp"):
        return QPixmap()
    size = reader.size()
    if size.isEmpty() or max(size.width(), size.height()) > 1024:
        return QPixmap()
    side = AVATAR_SIZE * 2
    reader.setScaledSize(QSize(side, side))
    image = reader.read()
    if image.isNull():
        return QPixmap()
    result = QPixmap(side, side)
    result.fill(Qt.GlobalColor.transparent)
    painter = QPainter(result)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing)
    circle = QPainterPath()
    circle.addEllipse(QRectF(0, 0, side, side))
    painter.setClipPath(circle)
    painter.drawImage(0, 0, image)
    painter.end()
    result.setDevicePixelRatio(2)
    return result


class ContributorButton(QPushButton):
    """带头像的个人主页按钮，账号太长时保留完整的悬停提示。"""

    def __init__(self, person: Contributor):
        super().__init__()
        self.setObjectName("Contributor")
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.setFixedHeight(66)
        self.setAccessibleName(f"{person.login}，{person.contributions} 次提交，打开 GitHub 主页")
        self.setToolTip(f"在 GitHub 上查看 {person.login}")
        self.clicked.connect(lambda: webbrowser.open(person.profile_url))
        row = QHBoxLayout(self)
        row.setContentsMargins(14, 8, 14, 8)
        row.setSpacing(12)
        self.avatar = QLabel(person.login[0].upper())
        self.avatar.setFixedSize(AVATAR_SIZE, AVATAR_SIZE)
        self.avatar.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.avatar.setObjectName("ProfileInitial")
        row.addWidget(self.avatar)
        text = QVBoxLayout()
        text.setSpacing(0)
        self.login = person.login
        self.name_label = QLabel(self.login)
        self.name_label.setObjectName("ProfileName")
        self.name_label.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        text.addWidget(self.name_label)
        count = QLabel(f"{person.contributions} 次提交")
        count.setObjectName("ProfileCount")
        text.addWidget(count)
        row.addLayout(text, 1)
        for label in self.findChildren(QLabel):
            label.setAttribute(Qt.WidgetAttribute.WA_TransparentForMouseEvents)

    def resizeEvent(self, event):
        super().resizeEvent(event)
        self.name_label.setText(self.name_label.fontMetrics().elidedText(
            self.login, Qt.TextElideMode.ElideRight, self.name_label.width()))


class ContributorPanel(QFrame):
    """按页显示公开贡献者，刷新失败时保留上一次成功的列表。"""

    def __init__(self):
        super().__init__()
        self.setObjectName("Card")
        self.setSizePolicy(QSizePolicy.Policy.Preferred, QSizePolicy.Policy.Minimum)
        self._manager: QNetworkAccessManager | None = None
        self._loading = False
        self._page = 1
        self._has_next = False
        self.buttons: dict[int, ContributorButton] = {}

        body = QVBoxLayout(self)
        body.setContentsMargins(20, 12, 20, 16)
        body.setSpacing(8)
        heading = QHBoxLayout()
        heading.setSpacing(8)
        title = QLabel("贡献者")
        title.setObjectName("CardTitle")
        heading.addWidget(title)
        self.summary = QLabel()
        self.summary.setObjectName("CardSub")
        heading.addWidget(self.summary)
        heading.addStretch(1)
        self.previous = self._action("上一页", lambda: self._load(self._page - 1))
        self.next_page = self._action("下一页", lambda: self._load(self._page + 1))
        self.refresh = self._action("刷新", self.reload)
        self.refresh.setAccessibleName("刷新 GitHub 贡献者")
        for button in (self.previous, self.next_page, self.refresh,
                       self._action("查看全部", lambda: webbrowser.open(f"{PROJECT_URL}/graphs/contributors"))):
            heading.addWidget(button)
        body.addLayout(heading)
        self.notice = QLabel()
        self.notice.setObjectName("CardSub")
        self.notice.setWordWrap(True)
        self.notice.hide()
        body.addWidget(self.notice)
        self.grid = QGridLayout()
        self.grid.setSpacing(8)
        for column in range(2):
            self.grid.setColumnStretch(column, 1)
        body.addLayout(self.grid)
        self._update_controls()

    @staticmethod
    def _action(text, callback):
        button = QPushButton(text)
        button.setObjectName("Ghost")
        button.setCursor(Qt.CursorShape.PointingHandCursor)
        button.clicked.connect(callback)
        return button

    def reload(self):
        """每次进入关于页时更新当前页，已有请求尚未结束时复用它。"""
        self._load(self._page)

    def _update_controls(self):
        multiple = self._has_next or self._page > 1
        self.previous.setVisible(multiple)
        self.next_page.setVisible(multiple)
        self.previous.setEnabled(not self._loading and self._page > 1)
        self.next_page.setEnabled(not self._loading and self._has_next)
        self.refresh.setEnabled(not self._loading)

    def _load(self, page: int):
        if self._loading or page < 1:
            return
        self._loading = True
        self.notice.hide()
        self.refresh.setText("加载中…")
        self._update_controls()
        self._get(api_url(page, PAGE_SIZE), partial(self._receive, page), api=True)

    def _get(self, url, callback, *, api=False):
        if self._manager is None:
            self._manager = QNetworkAccessManager(self)
        request = QNetworkRequest(QUrl(url))
        request.setTransferTimeout(10000)
        request.setAttribute(QNetworkRequest.Attribute.RedirectPolicyAttribute,
                             QNetworkRequest.RedirectPolicy.ManualRedirectPolicy)
        if api:
            for name, value in HEADERS.items():
                request.setRawHeader(name.encode("ascii"), value.encode("ascii"))
        reply = self._manager.get(request)
        reply.setReadBufferSize(MAX_RESPONSE + 1)

        def limit_response():
            if reply.bytesAvailable() > MAX_RESPONSE:
                reply.abort()

        def finished():
            status = reply.attribute(QNetworkRequest.Attribute.HttpStatusCodeAttribute)
            success = reply.error() == QNetworkReply.NetworkError.NoError
            data = bytes(reply.readAll().data()) if success else b""
            link = bytes(reply.rawHeader("Link").data()).decode("ascii", errors="ignore")
            reply.deleteLater()
            callback(status if success or status in (403, 429) else 0, data, link)

        reply.readyRead.connect(limit_response)
        reply.finished.connect(finished)

    def _receive(self, page: int, status: int, data: bytes, link: str):
        self._loading = False
        self.refresh.setText("刷新")
        try:
            if status not in (200, 204):
                raise ValueError
            people = parse_contributors(data) if status == 200 else []
        except (ValueError, RecursionError):
            message = ("GitHub 暂时限制了请求次数，请稍后重试。" if status in (403, 429)
                       else "未能加载 GitHub 贡献者，请检查网络后重试。")
            if self.buttons:
                message += " 仍显示上次加载的名单。"
            self.notice.setText(message)
            self.notice.show()
            self.refresh.setText("重试")
        else:
            self._page = page
            self._has_next = has_next_page(link)
            self._show_people(people)
        self._update_controls()

    def _show_people(self, people: list[Contributor]):
        previous, self.buttons = self.buttons, {}
        for button in previous.values():
            self.grid.removeWidget(button)
            button.hide()
            button.deleteLater()
        self.summary.setText(f"第 {self._page} 页" if self._has_next or self._page > 1
                             else f"共 {len(people)} 人")
        self.notice.setText("暂无公开贡献者")
        self.notice.setVisible(not people)
        for index, person in enumerate(people):
            button = ContributorButton(person)
            self.buttons[person.user_id] = button
            self.grid.addWidget(button, index // 2, index % 2)
            old = previous.get(person.user_id)
            if old and not old.avatar.pixmap().isNull():
                self._set_avatar(button, old.avatar.pixmap())
            self._get(person.avatar_url, partial(self._receive_avatar, person.user_id, button))

    def _receive_avatar(self, user_id, button, status, data, _link):
        if self.buttons.get(user_id) is button and status == 200 and len(data) <= MAX_RESPONSE:
            pixmap = _round_avatar(data)
            if not pixmap.isNull():
                self._set_avatar(button, pixmap)

    @staticmethod
    def _set_avatar(button, pixmap):
        button.avatar.setObjectName("ProfileAvatar")
        button.avatar.style().unpolish(button.avatar)
        button.avatar.style().polish(button.avatar)
        button.avatar.setPixmap(pixmap)
