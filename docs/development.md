# 在 Mac 上开发 Pug

Pug 将 React 前端嵌入 Rust 程序, 同一份 Linux 可执行文件提供 Web 服务和 CLI. Ubuntu 上的系统设置通过 D-Bus 读写, 服务和重启计划由 systemd 管理.

Mac 负责编辑源码和运行 Vite. Ubuntu 虚拟机负责 Linux 编译, 运行和系统设置测试. 开发后端以 root 身份运行并读写虚拟机里的 `/opt/pug` 和 `/var/lib/pug`. 请使用独立的开发虚拟机, 主机名和时区修改会真实生效.

## 准备环境

1. 在 Mac 上准备 Git, Make, Python 3.9+, rsync, OpenSSH 和 Rust stable. 使用 nvm 安装 Node.js 24.
2. 在 Apple Silicon Mac 的 UTM 中选择虚拟化 Linux, 安装 Ubuntu Server 24.04 LTS ARM64. 建议分配 4 核 CPU, 4 GB 内存和 32 GB 磁盘, 选择共享网络, 启用 OpenSSH Server.
3. 在虚拟机创建有 sudo 权限的普通用户, 以这个用户安装 Rust stable 和 Cargo. 在虚拟机执行以下命令安装构建工具.

```sh
sudo apt update
sudo apt install build-essential cmake pkg-config rsync
cargo --version
```

在 Mac 的 `~/.ssh/config` 中配置 SSH 别名, 将示例地址和账号换成虚拟机实际值.

```sshconfig
Host pug-dev
    HostName 192.168.64.2
    User ubuntu
```

先用 `ssh pug-dev` 核对主机指纹, 配置公钥登录并测试连接. 每条涉及虚拟机的命令都支持通过 `VM` 指定其他 SSH 目标, 例如 `make dev VM=ubuntu@192.168.64.2`.

## 在 Mac 上模拟 Wi-Fi

安装好本机 Rust 和 Node.js 24 后, 在项目根目录运行 `make dev-wifi`, 打开 [网络页面](http://localhost:19527/network). 本地预览用普通用户运行, Vite 和调试版 API 分别监听 `127.0.0.1:19527` 和 `127.0.0.1:19528`. 首次启动的登录凭据保存在 `.dev/preview-data/initial-login.json`.

- `sim0` 模拟 NetworkManager, 初始连接 `Pug-Studio`, 全局 Wi-Fi 开关控制两张模拟网卡.
- `sim1` 模拟 Netplan, 初始空闲, 可单独开关. 点击"附近的网络"后试连 `Pug-Lab` (WPA3) 或 `Pug-Guest` (开放网络). 模拟加密网络统一使用 `pug-wifi`.
- 测试重连时, 在已连接的网卡上开启"Pug 断线自动重连", 选择 1 分钟并保存, 点击"模拟掉线". 保持服务运行, 在下一次检查后查看连接记录. 点击"断开连接"会暂停自动重连, 手动连接成功后恢复.

模拟网卡、已保存网络、重连策略和连接记录保存在本机 `.dev/preview-data/wifi-sim.db`. 重新执行 `make dev-wifi` 会恢复上次状态. 使用 Ctrl+C 停止, 再运行 `make dev-local` 可切回普通 Mac 预览, 两种模式共用预览账号和登录会话. 真实无线设备、系统设置和任务执行通过下方 Ubuntu 环境联调.

## 第一次启动

在 Mac 上进入项目根目录, 执行以下命令.

```sh
make deploy
ssh -t pug-dev 'sudo pug stop'
make dev
```

`make deploy` 在 Mac 上构建前端, 将 Rust 源码和前端产物同步到虚拟机, 使用普通用户构建 Linux 优化版, 再通过 `sudo` 运行安装命令. 请保存安装终端显示的初始登录凭据. 重复安装沿用已有账号和配置. 开发会话使用相同的配置和数据库, 启动前需要停止已安装的 systemd 服务, 为调试后端释放 9527 端口.

打开 [http://localhost:19527](http://localhost:19527). 开发虚拟机的 `/opt/pug/config.toml` 应使用默认监听地址 `127.0.0.1:9527`.

开发子路径时, 先将虚拟机配置中的 `http.base_path` 设为 `"/ops/pug/"`, 然后在 Mac 执行 `PUG_BASE_PATH=/ops/pug/ make dev`. 打开 [http://localhost:19527/ops/pug/](http://localhost:19527/ops/pug/). Vite 会保留 API 路径前缀. 单文件程序在运行时读取 `config.toml`, 同一份二进制文件可部署在不同路径.

| 位置 | 地址 | 用途 |
| --- | --- | --- |
| Mac | `127.0.0.1:19527` | Vite 前端和 `/api` 代理 |
| Mac | `127.0.0.1:19528` | SSH 本地转发 |
| Ubuntu | `127.0.0.1:9527` | Pug 后端 |

## 日常调试

运行 `make dev` 后, Vite 负责前端热更新. 后端源文件, 构建脚本, 迁移或配置模板改变时, 开发脚本通过 rsync 增量同步, 编译成功后重启前台服务. 重新建立 SSH 终端时, 按需要输入虚拟机的 sudo 密码. 编译失败时, 运行中的后端继续提供上一次构建的版本.

按 Ctrl+C 结束开发会话. 需要恢复安装版时, 在 Mac 执行 `ssh -t pug-dev 'sudo pug start'`. 虚拟机重启后 systemd 会启动安装版, 再次开发前执行 `ssh -t pug-dev 'sudo pug stop'`.

| 命令 | 用途 |
| --- | --- |
| `make dev-web` | 单独启动前端 |
| `make dev-server` | 单独启动后端和 SSH 转发 |
| `make test` | 在 Mac 上运行前端, 开发脚本和 Rust 测试 |
| `make test-restore` | 在 Mac 上运行恢复回归测试, Linux 实机验证见[恢复演练](restore.md#恢复演练) |
| `make test-linux` | 在 Ubuntu 上运行 Rust 测试 |
| `make build-web` | 在 Mac 上生成 `web/dist` |
| `make build` | 在 Ubuntu 构建优化版并取回到 Mac 的 `build/pug-linux-arm64` 或 `build/pug-linux-amd64` |
| `make deploy` | 构建优化版并在 Ubuntu 调用 `pug install` |

虚拟机的源码快照和 Cargo 缓存保存在开发用户的 `~/.cache/pug-dev/`. 多次编译共用 `target` 目录. 本地构建统一标为开发版, 包括 `make build` 和 `make deploy` 使用的优化构建. 设置页会显示开发版提示, 在线检查和升级入口均已停用. 开发时通过源码构建新版本, 以 `make dev` 启动最新后端.

## 联调要点

### 配置和数据

程序安装在 `/usr/local/lib/pug/pug`, 命令入口为 `/usr/local/bin/pug`. `/opt/pug` 只保存配置和数据. 还原目录后执行目标架构的 `sudo ./pug install` 即可恢复, 具体步骤见[备份和恢复](restore.md).

[配置模板](../config.example.toml) 对应虚拟机中的 `/opt/pug/config.toml`. 出站代理按字段读取 `proxy.http`, `proxy.https` 和 `proxy.no_proxy`. 空字段分别回退到进程环境中的 `HTTP_PROXY`, `HTTPS_PROXY` 和 `NO_PROXY`. 排查代理问题时, 分别核对前台进程和 systemd 服务的环境.

管理员账号和任务定义保存在 `/opt/pug/data/pug.db`. `sudo pug stop` 成功后, `/opt/pug` 只含 `config.toml`, `data/pug.db` 和可选的 `data/reboot.json`.

登录会话保存在 `/var/lib/pug/sessions.db`, 任务运行记录和输出保存在 `/var/lib/pug/task-runs.db`. 两个本机库仅由 root 管理. 正常重启和重复安装会保留有效会话和运行历史. 在新系统恢复后需要重新登录, 运行历史从首次执行任务开始记录.

每条会话同时记录管理员修订号和账号指纹. 指纹由用户名与主库中的带盐密码哈希计算得出. 服务启动时只保留指纹和修订号均匹配的有效会话. 签发, 查询和续期时再次校验账号.

CLI 和 Web 服务通过 `/run/pug-maintenance.lock` 协调维护操作, 通过 `/run/pug-service.lock` 保证单实例运行.

在设置页的"账号与密码"中输入当前密码, 可以单独或同时修改用户名和密码. 新密码留空时保留原密码. 保存成功后, 所有设备都需要重新登录.

### 网络和无线管理

[网络页面](network.md)按主机实际网卡和管理服务提供功能. 在独立 Linux 环境使用支持无线网卡的设备或 mac80211_hwsim 虚拟无线电, 分别验证 NetworkManager 和 Netplan. 保持独立的控制台连接. 开发脚本会将 Netplan 辅助程序随 Rust 源码同步, 构建时嵌入可执行文件.

### 实时状态和并发编辑

[状态采集器](../src/system/monitor.rs) 每 2 秒通过 SSE 推送一次快照, [前端](../web/src/status/history.ts) 保留最近 60 秒的趋势. 通过反向代理联调时, 保留完整的子路径并关闭 SSE 响应缓冲.

系统设置和重启计划分别携带修订号 `revision`. 重启计划的修订号也包含系统时区. 写入时缺少修订号返回 HTTP 428, 修订冲突返回 HTTP 409 和最新值 `current`. [前端](../web/src/api/revision.ts) 更新服务器快照并保留本地草稿, 便于复现和核对多客户端冲突.

### 定时任务

[定时任务](tasks.md) 支持编辑脚本, 预览运行计划和查看运行记录. 在 Linux 虚拟机上使用 systemd 验证实际执行和超时处理.

创建和更新任务时提交完整定义. 省略 `task.plans` 或传入空数组都表示仅手动运行, 更新时会清空原有计划. 保存后使用返回的 `revision` 调用 `POST /api/tasks/{id}/run` 手动执行一次, 运行记录中 `trigger` 为 `manual`.

面板为每次手动运行生成独立的 `requestId` (32 位小写十六进制字符串), 随运行请求一起提交. 响应丢失时, 使用 `GET /api/tasks/{id}/run?requestId=原请求标识` 查询该次运行的状态和退出码. 查询范围为本机保留的运行记录. HTTP 404 表示暂时查不到匹配记录, 脚本可能已经执行. 再次运行需要用户重新确认.

调度器核对执行用户的授权后, 把本次运行的脚本和参数暂存在本机历史库中. systemd 临时服务 `pug-worker-<运行编号>.service` 调用当前程序的内部命令 `task-worker` 领取一次, 再由 `pug-task-<任务编号>.service` 以指定的执行用户运行脚本. 执行器负责采集输出, 将结果写入本机历史库后退出. 服务启动时及运行期间会核对这两个单元, 确认均已结束且缺少结果时才标记为已中断.

### 重启计划

**手动重启和定时重启都会真实重启开发虚拟机.** 点击"立即重启"并确认后, Pug 通过 systemd 重启整台主机. 页面每 4 秒读取主机运行时长, 最多等待 2 分钟. 确认主机已重新启动后, 页面自动刷新计划和开关机记录, 保留当前草稿.

"下次重启"按主机时间和系统时区显示已保存计划中最早的启用时间. 保存时遇到断线或超时, 页面会回读计划核对结果. 如果回读也失败, 点击"重新核对"会再次读取服务器上的计划.

[重启模块](../src/reboot/mod.rs) 将计划保存在 `/opt/pug/data/reboot.json`, 由 `pug-reboot.timer` 和 `pug-reboot.service` 独立执行. 停止 Web 服务后定时器仍然有效. 测试结束时请停用所有计划并保存.

每台主机最多保存 32 条计划, 同一星期几的同一分钟只能启用一次. 执行前按系统时区复核当前星期和分钟, 跳过已错过的任务. 开关机记录取自 wtmp, wtmpdb 或 systemd journal, 最多返回最近 30 个事件. 页面按相邻的开机和关机事件计算运行时长, 本次开机优先使用内核报告的运行时长.

## 发布

双架构构建, Immutable Releases 设置和更新校验流程见[发布文档](release.md).
