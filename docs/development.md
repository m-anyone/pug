# 在 Mac 上开发 Pug

Mac 负责编辑源码和运行 Vite. Ubuntu 虚拟机负责 Linux 编译, 运行和系统设置测试. 开发后端以 root 身份运行并读写虚拟机里的 `/opt/pug`. 请使用独立的开发虚拟机, 主机名和时区修改会真实生效.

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
| `make test-linux` | 在 Ubuntu 上运行 Rust 测试 |
| `make build-web` | 在 Mac 上生成 `web/dist` |
| `make build` | 在 Ubuntu 构建优化版并取回到 Mac 的 `build/pug-linux-arm64` 或 `build/pug-linux-amd64` |
| `make deploy` | 构建优化版并在 Ubuntu 调用 `pug install` |

虚拟机的源码快照和 Cargo 缓存保存在开发用户的 `~/.cache/pug-dev/`. 多次编译共用 `target` 目录. 本地构建统一标为开发版, 包括 `make build` 和 `make deploy` 使用的优化构建. 设置页会显示开发版提示, 在线检查和升级入口均已停用. 开发时通过源码构建新版本, 以 `make dev` 启动最新后端.
