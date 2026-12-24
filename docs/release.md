# 发布 Pug

在上游仓库 `mebtte/pug` 新建 `x.y.z` 格式的 Git 标签时, [Release 工作流](../.github/workflows/release.yml) 会将标签名写入 `PUG_VERSION`, 在对应架构的 Ubuntu runner 上执行测试并编译. 只有该工作流构建的优化版启用在线更新. 本地构建默认使用 `Cargo.toml` 中的版本号.

## 首次配置

在[上游仓库设置](https://github.com/mebtte/pug/settings)的 Releases 区域勾选 `Enable release immutability`, 启用 [Immutable Releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases). 此后每次发布时, GitHub 都会锁定该版本的标签和附件. 修复已发布的版本时, 使用新的版本号和标签.

在线更新信任 GitHub 提供的附件和摘要. 用仓库规则限制发布标签的创建权限, 并仅向受信任的维护者和发布工作流授予发布权限.

## 发布和验证

每个目标版本只支持从此前最近 30 个正式版直接升级. [发布脚本](../scripts/release.py) 分页读取 GitHub Releases, 只选用已发布且低于目标版本的正式版. 版本号采用 `x.y.z` 格式, 每段为无前导零的十进制整数. 按三段数字降序去重后取前 30 个, 跳号和跨主版本按实际版本数量计算.

发布前核对兼容范围内的配置和数据格式, 验证迁移并清理过期的版本专属逻辑. 在包含完整源代码和锁文件的提交上创建标签, 例如 `0.1.0`.

工作流通过 [GitHub Actions 队列](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax#example-queueing-multiple-pending-runs)依次处理发布. 两个架构的程序都内置同一份 `PUG_UPGRADE_FROM` 名单. [发布命令](https://cli.github.com/manual/gh_release_create)将名单写入发布说明首行的 `<!-- pug-upgrade-from:... -->` 注释, 后面保留自动生成的更新说明. 首次发布使用空名单.

两个架构均构建成功后, 工作流先将以下两个可执行文件上传到 Release 草稿, 再发布草稿.

- `pug-linux-amd64`
- `pug-linux-arm64`

在 [Releases 页面](https://github.com/mebtte/pug/releases)确认新版本带有 `Immutable` 标记和上述两个附件.

## 在线更新

升级前请[备份整个 /opt/pug](restore.md#在源机备份). 在设置页检查更新或运行 `sudo pug check-update` 时, Pug 从 [GitHub Releases API](https://docs.github.com/en/rest/releases/releases#get-the-latest-release) 获取最新版本. 有新版时, Pug 会核对该版本的兼容名单. 名单缺失或格式无效时, 检查会报告发布信息错误.

若提示版本不兼容, 从 [GitHub Releases](https://github.com/mebtte/pug/releases) 选择当前版本之后 30 个正式版以内的中间版本, 用 `sudo pug update <版本号>` 逐步升级. 每一步都按指定版本的名单验证. 例如连续发布 `1.0.0` 至 `1.0.31` 时, `1.0.1` 可以直接升级到 `1.0.31`. 从 `1.0.0` 出发, 可以先运行 `sudo pug update 1.0.30`, 确认服务正常后再运行 `sudo pug update` 升级到最新版.

执行升级时请确认目标版本并保持终端连接. Pug 根据兼容名单确认本机版本, 按本机架构选择附件, 下载时校验两个字段.

- `size` 与下载文件的字节数一致.
- `digest` 以 `sha256:` 开头, 后面的 64 位十六进制摘要与本地计算的 SHA256 一致.

两项校验都通过后, Pug 将候选程序从 `/var/cache/pug` 复制到程序所在的文件系统. 候选程序用内置名单复核来源版本. CLI 确认候选程序的版本号和完整名单与发布信息一致后, 原子替换 `/usr/local/lib/pug/pug`, 重启服务并核对 HTTP 返回的版本号. 15 秒内无法确认新版本时, CLI 尝试恢复并启动旧程序.

健康检查通过后, 上一版程序和校验信息保存在 `/usr/local/lib/pug/backup`, 供 `sudo pug rollback` 使用. 账号, 配置和数据库独立保存在 `/opt/pug`. 迁移到新主机时, 按[备份和恢复](restore.md)中的步骤执行 `install`.
