"""GitHub 贡献者的公开资料和固定仓库地址。"""
from __future__ import annotations

from dataclasses import dataclass
import json
import re

from product_meta import APP_VERSION

REPOSITORY = "SnowBall-Bqiu/github-desktop-zh"
PROJECT_URL = f"https://github.com/{REPOSITORY}"
HEADERS = {
    "User-Agent": f"github-desktop-zh/{APP_VERSION}",
    "Accept": "application/vnd.github+json",
    "X-GitHub-Api-Version": "2026-03-10",
}
MAX_RESPONSE = 512 * 1024
_LOGIN = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9-]{0,38}(?:\[bot\])?")


@dataclass(frozen=True)
class Contributor:
    """只保留显示所需字段。链接从可信域名和已校验的账号信息生成。"""

    login: str
    user_id: int
    contributions: int

    @property
    def profile_url(self) -> str:
        if self.login.endswith("[bot]"):
            return f"https://github.com/apps/{self.login[:-5]}"
        return f"https://github.com/{self.login}"

    @property
    def avatar_url(self) -> str:
        return f"https://avatars.githubusercontent.com/u/{self.user_id}?v=4&s=88"


def api_url(page: int, per_page: int) -> str:
    """按页构造固定仓库的请求，不跟随返回数据中的任意 URL。"""
    return (f"https://api.github.com/repos/{REPOSITORY}/contributors"
            f"?per_page={per_page}&page={page}")


def has_next_page(link: str) -> bool:
    """只读取 Link 中的分页标志，下一页仍由本地构造。"""
    return bool(re.search(r';\s*rel="next"', link))


def parse_contributors(data: bytes) -> list[Contributor]:
    """解析一页非匿名贡献者，异常响应交由界面或更新脚本处理。"""
    if len(data) > MAX_RESPONSE:
        raise ValueError("贡献者数据过大")
    rows = json.loads(data.decode("utf-8"))
    if not isinstance(rows, list) or len(rows) > 100:
        raise ValueError("贡献者列表格式异常")
    people = []
    seen = set()
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError("贡献者记录格式异常")
        login = row.get("login")
        user_id = row.get("id")
        count = row.get("contributions")
        if (not isinstance(login, str) or not _LOGIN.fullmatch(login)
                or type(user_id) is not int or not 0 < user_id < 2**63 or user_id in seen
                or type(count) is not int or not 0 <= count < 2**63):
            raise ValueError("贡献者账号或提交数异常")
        seen.add(user_id)
        people.append(Contributor(login, user_id, count))
    return people
