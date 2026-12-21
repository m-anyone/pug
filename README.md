# Pug

Pug 是为 Ubuntu Server 设计的单机管理面板. Rust 服务内嵌 React 前端, 由 systemd 以 root 身份运行. 一个 Linux 可执行文件同时提供 Web 服务和英文 CLI.

- **状态** 展示 CPU, 内存, Swap, 磁盘, 网络和主机信息. 打开页面后每 2 秒通过 SSE 推送一次, 浏览器保留最近 60 秒的趋势.
- **重启计划** 按星期和时间安排主机重启, 查看最近 30 条开关机记录.
- **系统** 读取和修改设备名及系统时区. 时区列表来自主机, 保存后从 systemd 重新读取.
- **设置** 展示 Pug 版本. 正式版点击检查更新时查询 `mebtte/pug` 的最新正式 Release.

桌面侧栏可以收起为图标, 浏览器按部署路径记住选择. 手机端使用抽屉菜单.

本地构建为开发版, 在线更新已停用. GitHub 正式版支持在网页或 CLI 手动检查更新, 并通过 CLI 确认安装.

## 安装

使用运行 systemd 和系统 D-Bus 的 Ubuntu 主机. 从 [GitHub Releases](https://github.com/mebtte/pug/releases) 下载对应的程序, x86_64 选择 `pug-linux-amd64`, aarch64 选择 `pug-linux-arm64`. 将文件命名为 `pug` 后执行以下命令.

```sh
chmod +x pug
sudo ./pug install
```

安装器将程序复制到 `/opt/pug/pug`, 创建 `/usr/local/bin/pug` 软链接和 `/etc/systemd/system/pug.service`, 设置开机自启并检查 HTTP 服务. 首次安装会在终端显示随机生成的 8 位用户名和 20 位密码, 请立即保存. 重装时沿用已有数据.

默认监听 `127.0.0.1:9527`. 可以通过 `sudo ./pug install --host 127.0.0.1 --port 9527` 指定首次安装参数.

## 访问面板

在个人电脑上连接服务器并保持 SSH 会话, 然后打开 [本地面板](http://127.0.0.1:19528/).

```sh
ssh -N -L 127.0.0.1:19528:127.0.0.1:9527 user@server
```

### 部署到子路径

默认入口为 `/`. 例如希望通过 `https://example.com/ops/pug/` 访问, 首次安装可执行 `sudo ./pug install --base-path /ops/pug`. 已安装的实例在 `/opt/pug/config.toml` 的现有 `[http]` 段中设置以下字段.

```toml
base_path = "/ops/pug/"
trusted_proxies = ["127.0.0.1"]
```

执行 `sudo pug config check` 和 `sudo pug restart`. 路径以 `/` 开头, 每段可使用英文字母, 数字和 `-_.~`, 且每段要有实际名称. Pug 会补齐末尾斜杠. 修改路径后, 在新入口重新登录. 使用 SSH 转发时, 对应地址为 [http://127.0.0.1:19528/ops/pug/](http://127.0.0.1:19528/ops/pug/).

在反向代理上配置 HTTPS 证书并保留完整请求路径. 下面是同机 Nginx 的 HTTPS 站点片段. `proxy_pass` 的值以端口号结尾, 让上游收到 `/ops/pug/api/...`. 部署在根路径时, 把 `location` 改成 `/`.

```nginx
location /ops/pug/ {
    proxy_pass http://127.0.0.1:9527;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_buffering off;
}
```

`http.trusted_proxies` 只填写由管理员控制且会设置转发头的代理地址. 同一个域名下的网页共享浏览器同源权限, 请确保该域名下的应用都可信.

## 重启计划

选择每天或一周中的任意几天, 填写 24 小时制的时间, 打开启用开关后点击保存并确认. 新计划初始为停用状态. 最多保存 32 条, 同一星期几的同一分钟只能启用一次. 计划按主机的系统时区执行, 更改时区后以新时区为准.

**到点会重启整台主机, 中断正在运行的服务和连接.** 计划保存在 `/opt/pug/data/reboot.json`, 由 `pug-reboot.timer` 和 `pug-reboot.service` 执行. 停止 Web 服务后计划依然有效. 执行前会核对当前星期和分钟, 错过的任务直接跳过. 停用所有计划并保存即可移除定时器.

开关机记录来自主机的 wtmp, wtmpdb 或 systemd journal. 可见记录取决于日志保留情况. 仅有当前开机信息时, 面板显示内核报告的启动时间.

## 多客户端编辑

系统设置和重启计划分别携带修订号. 其他客户端已保存修改时, 原页面保留草稿并显示服务器的最新值, 核对后再保存. 重启计划的修订号也包含系统时区. API 写入缺少修订号时返回 HTTP 428, 修订冲突时返回 HTTP 409 和最新值.

## 配置与维护

[默认配置](config.example.toml) 安装到 `/opt/pug/config.toml`. 出站请求分别读取 `proxy.http`, `proxy.https` 和 `proxy.no_proxy`. 各字段为空时分别读取进程环境中的 `HTTP_PROXY`, `HTTPS_PROXY` 和 `NO_PROXY`. 通过 systemd 启动的服务使用服务自身的环境. 修改配置后执行 `sudo pug config check` 和 `sudo pug restart`.

| 命令 | 用途 |
| --- | --- |
| `pug --help`, `pug --version` | 查看命令或版本 |
| `sudo pug start`, `stop`, `restart`, `status` | 管理服务, 重启前检查配置 |
| `sudo pug serve` | 在前台运行已安装的服务 |
| `sudo pug logs -f -n 100` | 从 journald 读取最近 100 条日志并跟踪 |
| `sudo pug config`, `sudo pug config check` | 查看配置或验证配置 |
| `sudo pug username`, `reset-username`, `reset-password` | 查看或重置管理员凭据, 重置后撤销现有会话 |
| `sudo pug check-update` | 在正式版手动查询最新版本和更新日志 |
| `sudo pug update` | 在正式版确认安装已签名的更新 |
| `sudo pug rollback` | 确认后恢复本地备份的上一版本 |
| `sudo pug uninstall` | 移除服务, 定时器和程序, 保留配置, 账号数据和已停用的计划 |
| `sudo pug uninstall --purge` | 确认后同时清理 Pug 配置和数据 |

账号和会话保存在 `/opt/pug/data/pug.db`. 备份时先停止服务, 复制配置文件和完整的 `data/` 目录, 再启动服务. `backup/` 保存上一份程序和校验信息, `cache/` 用来暂存更新. 程序回滚保留现有数据库.

CLI 和 Web 服务使用 `/run/pug-maintenance.lock` 和 `/run/pug-service.lock` 协调写入和服务启动. 进程退出时释放锁, 系统启动时重建运行时目录.

## 开发和发布

- [macOS 和 UTM 开发环境](docs/development.md) 包含 `make dev`, `make test` 和 `make build` 的使用方法.
- [版本和签名](docs/release.md) 说明如何配置发布密钥和构建两个 Linux 架构.
- [许可证](LICENSE)
