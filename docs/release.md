# 发布 Pug

在上游仓库 `mebtte/pug` 新建 `x.y.z` 格式的 Git 标签时, [Release 工作流](../.github/workflows/release.yml) 会将标签名写入 `PUG_VERSION`, 在对应架构的 Ubuntu runner 上执行测试并编译. 只有该工作流构建的优化版启用在线更新. 本地构建默认使用 `Cargo.toml` 中的版本号.

## 首次配置

在[上游仓库设置](https://github.com/mebtte/pug/settings)的 Releases 区域勾选 `Enable release immutability`, 启用 [Immutable Releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases). 此后每次发布时, GitHub 都会锁定该版本的标签和附件. 修复已发布的版本时, 使用新的版本号和标签.

在线更新信任 GitHub 提供的附件和摘要. 用仓库规则限制发布标签的创建权限, 并仅向受信任的维护者和发布工作流授予发布权限.

## 发布和验证

发布前检查新的数据库迁移与上一版的兼容性. 在包含完整源代码和锁文件的提交上创建标签, 例如 `0.1.0`. 两个架构均构建成功后, 工作流先将以下两个可执行文件上传到 Release 草稿, 再发布草稿.

- `pug-linux-amd64`
- `pug-linux-arm64`

在 [Releases 页面](https://github.com/mebtte/pug/releases)确认新版本带有 `Immutable` 标记和上述两个附件.

## 在线更新

管理员在已安装的服务器上运行 `sudo pug update`, 确认目标版本并保持终端连接. Pug 从 [GitHub Releases API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) 获取最新版本, 按本机架构选择附件, 下载时校验两个字段.

- `size` 与下载文件的字节数一致.
- `digest` 以 `sha256:` 开头, 后面的 64 位十六进制摘要与本地计算的 SHA256 一致.

两项校验都通过后, Pug 将候选程序从 `/var/cache/pug` 复制到程序所在的文件系统, 原子替换 `/usr/local/lib/pug/pug`. CLI 重启服务并核对 HTTP 返回的版本号. 15 秒内无法确认新版本时, CLI 尝试恢复并启动旧程序.

健康检查通过后, 上一版程序和校验信息保存在 `/usr/local/lib/pug/backup`, 供 `sudo pug rollback` 使用. 账号, 配置和数据库独立保存在 `/opt/pug`. 首次从旧目录布局升级时, 按[备份和恢复](restore.md)中的步骤执行新版 `install`.
