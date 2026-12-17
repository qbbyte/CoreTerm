# CoreTerm

[![CI](https://github.com/qbbyte/CoreTerm/actions/workflows/ci.yml/badge.svg)](https://github.com/qbbyte/CoreTerm/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/qbbyte/CoreTerm?include_prereleases&sort=semver)](https://github.com/qbbyte/CoreTerm/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**一体化 SSH 终端 + SFTP 文件管理桌面客户端。** Tauri 2 + Rust(russh) + Vue 3 + xterm.js。

安装包只有几 MB（WebView 用系统自带的），不用背 Electron 那套运行时；终端与文件面板共用同一条 SSH 连接，只认证一次。

MobaXterm 功能全但只跑在 Windows 且体积大，Tabby 是 Electron，FinalShell 偏运维监控。CoreTerm 的取舍是：**只做「终端 + SFTP + 一点点系统观测」，把这个组合的交互做顺手** —— 连上之后该有的都在一屏里，不连的时候也不空转。

![主机库](docs/screenshots/01-hosts.png)

## 目录

- [特性](#特性)
- [界面](#界面)
- [安装](#安装)
- [从源码构建](#从源码构建)
- [快捷键](#快捷键)
- [目录结构](#目录结构)
- [配置与数据位置](#配置与数据位置)
- [自动更新](#自动更新)
- [质量校验](#质量校验)
- [已知限制与路线图](#已知限制与路线图)

## 特性

### 主机库

- **快速连接与最近连接**：顶栏输入 `user@host[:port]`（也认 `ssh://` 与 IPv6 方括号）回车即开标签。主机库里已有同一台机器就直接打开；系统凭据库存过这台机器的密码就自动连，否则标签停在密码框，输完回车即可。临时标签的终端工具栏有「保存为会话」，可在弹窗里补名字、分组与认证方式后收进主机库（沿用当前连接，不用重连）。左栏「最近连接」按成功连接的时间倒序，会话删掉后自动消失。
- **星标置顶**：主机行悬停点星，标过的机器在所有视图里都排在未标的前面；「最近连接」视图仍严格按时间排，不受星标影响。
- **多级会话分组**：分组不是一张表，就是会话上的一个 `/` 分隔路径（`生产/华东/Web`）。主机库把分组铺成一张**分组表格**（参考 Motty 的排法）：一个分组一条标题行，左边一条按根分组取色的色条、名字后面跟子树主机数，点标题就地折叠；主机行排在自己那一层标题下面，逐级缩进。同一棵子树共用一条颜色，扫一眼能归堆。旧数据里的单层分组（`生产`）天然就是一层，`sessions.json` 不用迁移，删空一个目录它自己就消失。
- **拖拽改层级**：主机行拖到分组标题上就是移进去，标题拖到标题上整棵子树跟着走，拖到「全部主机」那个 chip 回到根级（拖的是主机就等于移出分组）；拖进自己的子孙会被拒绝（不然层级会被搬没）。标题悬停出五个动作：新建子分组、就地改名（子树跟着改）、上移、下移、删除。删除分三种说法 —— 组里有主机叫「解散」并提示退回「未分组」，只有空子目录叫「删除目录」并说明会连子目录记录一起清，两者都没有才是「删除空目录」；确认卡的按钮也跟着变成「解散 / 删除」。
- 搜索同时匹配名称、`user@host`、地址、系统名和分组；「最近连接」是筛选行里的第二个 chip。搜索与最近连接时不铺分组标题，主机退成平铺列表、分组缩成一列小胶囊——结果散落在折叠起来的分组里比没有结果更恼人。主机列表与 SFTP 共用虚拟滚动，只渲染可视区，几百台也不会卡（主机库是标题 34px、主机行 44px 混排，走的变高版本）；搜索框按 `Esc` 直接清空。
- **空目录与手动排序**：筛选行最右的「新建分组」能先建目录再往里放机器，名字带 `/` 可一次建多层（`生产/华东`），标题上悬停点文件夹图标则在它下面建子分组；建完滚到新标题并闪一下。同层顺序按你排的记住，没排过的仍按拼音跟在后面。显式建过的空目录会一直留着，只有主机、没有手动建过的目录仍随最后一台主机消失。
- **加密会话包**：把会话（主机、分组、连接方式）连同可选的已存密码导成一个文件，可以只勾选要带走的分组，换机器或交给同事直接用。文件是 AES-256-GCM 密文，密钥由口令经 PBKDF2-SHA256（21 万轮）派生，口令不入盘、不写进文件头；导入按 `user@host:port` 去重，已存在的一律跳过不覆盖，只给本次新建的会话还原密码。
- **它不再兼任终端的空状态**：一个标签都没开时，中间显示的是欢迎页（快速连接 + 最近连接 + 四个常用入口），要管理会话点左侧导航的「主机库」或 `Ctrl+Shift+F`。这一页也不再自带分组树——左列那棵树是唯一的树，同屏不会并排出现两棵。

### 连接与认证

- 密码、私钥（含带口令的加密私钥，RSA 自动协商 `server-sig-algs`）、系统 ssh-agent 三种认证形态；密码被拒时自动再走 keyboard-interactive，服务器要 OTP / 二次口令会弹窗收答案（答案只用于这次连接，不落盘）。私钥口令可以托管进系统凭据库（按私钥路径存），重连与工作区自动恢复时自动回填。要求 `publickey,password` 两步认证的服务器也支持：私钥（或 agent）通过第一因子后，用连接栏里的可选密码框完成第二因子，缺密码时会明确提示。连接超时 15 秒，等待验证码最多 2 分钟。
- **host key 校验走 `known_hosts` + TOFU**：首连弹指纹确认，确认后按 OpenSSH 兼容格式落盘；同时会读系统 `~/.ssh/known_hosts`（含 `HashKnownHosts` 哈希条目），在终端里 ssh 过的机器进来不用再确认一遍。指纹变化直接阻断，给出「已保存 / 本次提供」两个指纹，确认新指纹后写进应用自己的记录（不改系统文件）。
- **SSH 密钥管理**：「设置 → 密钥」生成 ed25519 密钥、查看与复制公钥、把公钥写进已连接主机的 `authorized_keys`（幂等；Linux / macOS 目录 700 / 文件 600，Windows 远端自动识别 cmd / PowerShell 并写 `%USERPROFILE%\.ssh`），成功后可直接把该会话改成私钥登录；托管目录里的密钥支持重命名与删除（删除需二次确认）。也能浏览 `~/.ssh` 或任意位置的已有私钥，只读取指纹与公钥、不复制文件。生成的私钥只存在应用数据目录，界面只暴露公钥；新建会话选好私钥后也能就地查看指纹、复制公钥。
- **`ForwardAgent`**：会话可勾选把本机 ssh-agent 转发给远端（等价 `ssh -A`），远端再往内网跳时直接用本机 agent 里的密钥，私钥不外落。
- **断线自动重连**：非主动断开时每 3 秒重试、最多 3 次，连上即清零；主机密钥变更属于安全事件，立即停下交给人处理。
- **经由代理 / 跳板机**：SOCKS5 前置代理，或多跳跳板链 —— 一串跳板逐层 `direct-tcpip` 往里穿，每跳可独立配用户名、密码、私钥或系统 ssh-agent（也可继承目标会话的认证方式，密码认证自动支持键盘交互 / OTP 验证码）；每台机器的指纹各按自己的 `known_hosts` 记录校验。新建会话里可点「测试链路」逐跳探测连接与认证，按阶段显示耗时与失败原因（不建终端、不占会话）；单跳会话一键保存，编辑时还能继续加跳。
- 30 秒 keepalive，连续 3 次无回应才判定断线。

### 终端

- 每个标签一份独立 xterm 实例与一条 SSH 会话，切标签只改可见性不重连；关标签必然 `ssh_disconnect`。
- 输出经 **base64 + 流式 TextDecoder** 送到 xterm，跨包截断的多字节字符不乱码；优先 WebGL 渲染，不可用时自动回退。
- **会话级字符集**：状态栏右下角的编码按钮可在 UTF-8 / GBK / GB18030 / Big5 / Shift_JIS / EUC-JP / EUC-KR / Latin-1 之间切，切完不用重连，只影响之后收到的字节（屏幕上已有的字符不重排）；值跟着会话存进 `sessions.json`，下次连同一台老机器不用再改。
- **自动会话日志**：会话可勾选「自动记录终端输出」，连上就把原始字节落盘（含颜色与光标控制，`cat` 或支持 ANSI 的编辑器能还原现场），一条连接一个文件、文件名带时间戳，断开不会被下一次覆盖；设置 → 数据里可设「最多保留 N 份」，新建日志与启动时自动按时间删旧、跳过正在录制的文件，也可手动清理或一键打开日志目录。文件在接入 PTY 时开好，登录 banner 与首个提示符不会漏；终端工具栏显示「录制中」红点，鼠标悬停能看到文件路径。SSH 与本地终端都覆盖。
- **工作区恢复**：退出时的标签、顺序、分屏方向与当前所在页面（终端 / 主机库 / 批量）都会记住，下次启动原样捡回来。能自己认证的会话（agent / 私钥 / 已存密码）恢复后自动重连，其余停在未连接状态并提示重新输入密码；已被删除的会话不留空标签。本地终端标签一并重建并直接起 shell。
- **识别远端系统**：连上后读一次 `/etc/os-release` 与 `uname -s`（没有 `os-release` 的老系统接着看 `/etc/redhat-release`、`/etc/alpine-release` 等标记文件），把发行版与版本存回会话，主机列表按系统显示官方彩色 logo（Ubuntu 橙圈、Debian 螺旋、Fedora 的 f、Rocky 的山、FreeBSD 的小恶魔…），断开与重启后依然在。失败不影响连接，可手动重跑识别。
- **分屏**：当前标签切成左右或上下两块，各跑一条独立连接，对照日志不用来回切。
- **命令广播**：当前终端的输入同时发往其它已连接会话，一次性在几台机器上跑同一条命令；开启后顶部有红色提示条，只能手动关，且不持久化。
- **快捷命令 + 最近历史**：常用命令存一条，点一下插到提示符（不自动回车）；历史按时间倒序，行首带空格的命令不记。
- **拖拽插入路径**：文件拖到终端画布，松手把本地绝对路径以 POSIX 单引号转义后粘到当前命令后。
- 输出里的 URL 可单击，用系统默认浏览器打开；回滚缓冲可导出成纯文本 `.log`。

### 本地终端

- **本机 shell 与 WSL**：主机库右上角「本地终端」列出探测到的 PowerShell 7 / Windows PowerShell / cmd 与已安装的 WSL 发行版，选中即开标签。Windows 走 ConPTY、macOS / Linux 走 pty，交互式程序、方向键、补全都正常。它和 SSH 终端共用同一套渲染、分屏、查找、历史与拖路径；SFTP、监控、端口这些依赖远端的页签在本地标签下自动留空。
- 本地会话不落盘（没有地址和凭据可存），关掉标签就没了；它的输入、尺寸、关闭与 SSH 终端走同一条命令，后端按会话 id 路由。

### 文件（SFTP）

- 与终端**共用同一条 SSH 连接**：目录浏览、新建、重命名、删除、上传、下载、整个文件夹递归传输。
- **筛选、排序与面包屑**：目录列表支持按名称筛选（不区分大小写，`Esc` 清空，切目录自动清空），点「名称 / 大小 / 修改时间」表头切换升降序并记住偏好，目录始终排在文件前面；远端路径条可点层级或直接输入跳转，双栏的本机侧也拆成可点击的面包屑。
- **面板内拖拽移动**：把远端文件或文件夹拖到同目录的文件夹行、面包屑层级或「上一级」按钮上即可移动（目标目录已有同名项会拒绝并提示，不覆盖）；拖到自己或自己的子目录会被忽略。
- **断点续传 + 原子替换**：先写 `.coreterm-part` 临时文件，中断后重传自动续上；传完才 `posix-rename` 覆盖目标，中途不留半截文件。
- **真实传输队列**：64 KB 分块读写，进度事件驱动；整个文件夹只占一条任务（显示 `48/126` 文件计数），不会刷出几百行。支持**暂停 / 继续**、**全部暂停**、**全局限速**（设置 → 文件传输，或不限速）与**重启保留**：队列元数据与进度自动落盘（最多 100 条），重启后未完成任务标记为「已中断」，工作区自动重连上原会话后会自动续传，也可在传输抽屉点「全部继续」；单文件从断点续传，目录续传自动跳过目标端已完整且无 `.coreterm-part` 残留的文件，失败 / 取消 / 中断任务可按原会话重试。队列可按「全部 / 未完成 / 失败 / 已完成」筛选，失败页支持一键全部重试；运行中任务显示预计剩余时间。每任务可单独限速（跟随全局 / 512K / 1M / 2M / 5M），队列可拖动排序；目录任务会逐文件隔离失败，失败清单可展开并单独重试某个文件；上传 / 下载完成后尽量还原文件权限与 mtime（服务端拒绝时忽略，不影响传输结果）。设置里可开启**完成后 SHA-256 校验**：每个文件提交后回读两侧比对，目录续传跳过前也会先校验，不一致会判失败并进入失败清单。每条 SSH 连接最多同时传输 3 个任务，暂停时释放并发槽，避免大文件挤占终端与目录浏览。
- 上传前探测同名条目并展示双方大小与修改时间；同名目录会额外扫描内部同名文件数与较新文件数（上限 1000 个并标注）。冲突弹窗支持**逐文件选择**覆盖 / 跳过 / 保留两者（远端自动改名为 `name (1).ext`），同名目录还能选「增量合并」（覆盖同名文件）或「仅同步较新」（按 mtime 跳过远端不旧于本地的文件，其余合并进目录），文件一键「只传较新」按 mtime 覆盖或跳过；符号链接不跟随；单次超过 20000 个文件直接中止并提示打包。
- **远端文本预览**：双击直接看内容，只读、不落盘，按 256 KB 增量加载，二进制自动识别拒绝渲染；编码自适应（BOM / UTF-8 / GBK / Big5 / Shift_JIS）。
- **用本机编辑器打开远端文件**：落到临时目录，每 1.5 秒比对 mtime，保存即回传（同样走临时文件 + 原子替换）。
- **权限与属主**：右键「权限与属主」，`rwx` 勾选与八进制并排编辑，属主 / 属组可改 `uid` / `gid`；只发改动过的字段，改属主被服务端拒绝时原样报错，不假装成功。

### 转发与批量执行

- **端口转发 `-L` / `-D` / `-R`**：本地映射、SOCKS5、远程暴露都支持；默认只绑 `127.0.0.1`，绑 `0.0.0.0` 会提示暴露风险；断开即停、端口立即释放。转发在右侧「转发」页签里配，面板太窄时点标题栏的「浮到独立窗口」把它放大，浮窗与页签共用同一份草稿与规则。
- 规则可存进会话（连上自动开），也可收进**全局收藏**（任何连接建立都尝试开一次，同一端口被占时静默跳过并记日志）。
- **多机批量执行**：勾一组主机、写一条命令，一次跑完并把每台的 stdout / stderr / 退出码排成一列，跑完即断，不需要先开终端。

### 观测

- **资源监控**：负载 / CPU / 内存 / 磁盘四张卡片 + 每核负载条 + 完整分区表 + 网络上下行双线走势，全部来自远端 `/proc`，一条 `exec` 读完，服务器上不用装任何东西；只在面板打开时每 2 秒采一次。
- **端口占用**：`ss -tulnp`（退回 `netstat -tulnp`），按端口排序、TCP / UDP 过滤、10 秒一轮；进程名需要 root 时会明确提示而不是显示空白。
- **防火墙**：与端口同一页的「防火墙」子视图，一个 `exec` 采完 `ufw status verbose` / `firewall-cmd --list-all` / `nft list ruleset` / `iptables -S`，先看谁在生效再挑后端，报「后端 + 是否启用 + 入/出默认策略 + 规则表」；ufw 要 root、firewalld 走 D-Bus 不用 root 这一区别如实反映，读不到就说「需要 root」而不是显示空表。**只读**：改规则要 reload，`ufw enable` 时没放行 22 会把当前连接一起掐掉，这类操作留给面板和命令行。端口每一行末尾带一个状态点（放行 / 仅特定来源放行 / 未放行），把「端口在听」和「防火墙放不放行」两件事对上。
- **事件日志**：本机的连接 / 断开 / 传输 / 转发 / 错误按时间倒序记，带级别圆点与「仅看异常」，跨天的行会补日期；**落盘保留最近 300 条，重启接着记**。终端里敲了什么、回了什么一律不进 —— 它不是审计日志，也不替代 `journalctl`。
- **服务日志**：直接跟读远端文件或 `journalctl`，不用开终端敲 `tail -f`。

### 界面

- **四套界面主题**（浅色 / 纸感 Solarized / 深色 / 夜色 Tokyo Night），全部走 `design-system/tokens.css` 的变量，组件里不写主题分支；终端配色是独立开关，可以「夜色界面 + 浅色终端」。
- 四列布局可拖可收：68px 图标 + 文字导航（980px 以下回落成 56px 图标条）/ 左列（上：会话树，下：SFTP）/ 浮起卡片式终端 / 右侧工具面板（监控·转发·服务日志·传输·网络·日志）。左列与工具面板的宽度、文件区的高度都记进 localStorage，双击边界回默认。
- 左列借鉴的是 MobaXterm 那种「左边一列管所有会变的列表」：切机器和传文件是同一件事的两半，放一列里视线不用横跨整个窗口。没照抄它的双栏 SFTP —— 212–300px 里再切两半，两边都只剩文件名，所以窄列只放远端一栏，`Ctrl+Shift+B` 收起整列。还没连主机（或当前是本地终端）时，文件区收成一行 `SFTP 文件 · 连上主机后显示`，高度先还给会话树；连上后展开到上次拖的高度。
- 左列那棵树能纯键盘走：`Tab` 进树后用 `↑↓` 走行、`→` 展开或进子级、`←` 收起或回父级、`Enter` 连接或展开、`F2` 编辑当前主机（焦点停在行上，不会在几百行里逐个 Tab）。右键出菜单：主机给连接 / 编辑 / 复制地址 / 星标 / 删除，目录给新建子分组 / 解散，空白处给新建分组与新建主机。删除、解散都先弹应用内确认，说清「主机退回未分组」还是「只删目录记录」。
- 系统托盘与传输通知：托盘图标常驻，单击显示主窗口，右键可显示或退出；设置 → 数据可开启「关闭窗口时最小化到托盘」，后台传输不中断。目录任务、16 MB 以上大文件以及失败任务结束时可弹系统通知，可单独关闭。
- 窄窗（≤1100px）左列与工具面板都改为滑出浮层（左列从左、工具面板从右），终端拿回整块宽度；连上机器、点空白处或按 `Esc` 收起左列浮层。两块浮层互斥，窗口跨过 1100px 断点时一起收起（不会出现「缩一下窗口，左列突然盖住终端」）。
- 自绘标题栏：多标签可横向滚动、溢出可滚轮、切标签自动滚入视野；窗口按钮是圆角胶囊，最大化后图标变「还原」。

## 界面

夜色主题下的同一页 —— 主题切换只换配色，布局与密度不变：

![主机库 · 夜色](docs/screenshots/02-hosts-night.png)

资源监控直接读远端 `/proc`，每核负载、分区表、网络双线都在一屏：

![资源监控](docs/screenshots/03-sys.png)

事件日志带级别圆点与「仅看异常」，跨天补日期，落盘保留最近 300 条：

![事件日志](docs/screenshots/04-log.png)

设置 · 外观：主题、主机图标配色、终端字体与字号，下面直接给预览：

![设置](docs/screenshots/05-settings.png)

新建会话：两列栅格，代理与跳板机折叠在「经由代理 / 跳板机」里：

![新建会话](docs/screenshots/06-new-session.png)

跳板链按「从外到里」逐跳排开，每跳自己的地址、账号、密钥与「记住密码 / 记住口令」：

![跳板链](docs/screenshots/09-hop-chain.png)

SFTP 右键「权限与属主」：`rwx` 点选与八进制联动，属主 / 属组改数字 `uid` / `gid`：

![权限与属主](docs/screenshots/10-perms.png)

选中一层目录就只剩它的整棵子树，右侧标题栏写明「在哪一层、几台」：

![多级分组](docs/screenshots/08-groups.png)

窄窗下先收分组列（树里已经有层级）、再收系统列，地址与状态永远留着：

![窄窗](docs/screenshots/07-narrow.png)

## 安装

### 下载安装包

到 [Releases](https://github.com/qbbyte/CoreTerm/releases) 拿对应平台的产物：

| 平台 | 文件 | 安装方式 |
| --- | --- | --- |
| Windows | `.msi` 或 `_x64-setup.exe` | 双击安装；没有管理员权限时选「仅为我安装」 |
| macOS | `.dmg`（universal） | 拖进「应用程序」。Intel 与 Apple Silicon 通用 |
| Linux | `.AppImage` 或 `.deb` | `chmod +x` 后直接运行，或 `sudo dpkg -i` |

macOS 的包目前**未做代码签名与公证**，首次打开会被 Gatekeeper 拦下：右键应用图标选「打开」，或在终端执行一次

```bash
xattr -dr com.apple.quarantine /Applications/CoreTerm.app
```

### 系统要求

| 平台 | 最低版本 | 额外依赖 |
| --- | --- | --- |
| Windows | 10 1809 及以上 | WebView2 运行时（Windows 11 自带，Windows 10 安装包会自动装） |
| macOS | 12 (Monterey) 及以上 | 无 |
| Linux | 主流发行版 | WebKitGTK 4.1；`.deb` 会自动拉依赖，AppImage 需系统自带 `webkit2gtk-4.1` |

密码托管走系统凭据库，Linux 上需要 Secret Service（GNOME Keyring / KWallet）。缺了它终端和 SFTP 照常能用，只是「记住密码」不可用。

## 从源码构建

需要 Node 20+ 与 Rust 1.77+（CI 固定 1.96.0，clippy pedantic 每版可能新增 lint，升级 Rust 属显式动作）。

```bash
npm install
npm run tauri:dev     # 开发（自动拉起 vite + tauri 窗口）
npm run tauri:build   # 打包，产物在 src-tauri/target/release/bundle/
```

只调前端、不起 Rust 时：`npm run dev` 后访问 http://localhost:1420（此时终端无法真正连接，属预期）。

| 脚本 | 作用 |
| --- | --- |
| `npm run dev` | 仅前端（Vite，端口 1420） |
| `npm run build` | 前端产物（`dist/`），Tauri 编译期需要它存在 |
| `npm run typecheck` | `vue-tsc --noEmit` |
| `npm run test` | `vitest run`（126 条） |
| `npm run tauri:dev` / `tauri:build` | 带 Rust 的开发 / 打包 |

### 安装版与绿色版

同一份代码出两种形态，互不影响：

| 形态 | 命令 | 产物 |
| --- | --- | --- |
| 安装版 | `npm run build:installer` | `src-tauri/target/release/bundle/` 下的 `.msi` / `_x64-setup.exe`（macOS `.dmg`，Linux `.deb`） |
| 绿色版 | `npm run build:portable` | `out/CoreTerm_<版本>_portable_x64.zip` |
| 两个都要 | `npm run build:both` | 上面两项 |

绿色版就是 release 里的可执行文件加一份使用说明压成的 zip：不写注册表、不需要管理员权限，解压双击即用，删掉文件夹即卸载。数据目录与安装版相同（`%APPDATA%\com.qbbyte.coreterm`），**覆盖 exe 即完成升级**；代价是没有自动更新，也不创建快捷方式与文件关联。

发布时 CI 会把两种产物一起挂到 Release：Windows 是安装包 + `_portable_x64.zip`，macOS 是 `.dmg` + `_portable_macos.zip`，Linux 是 `.deb` + `.AppImage`（AppImage 本身就是绿色版）。

Windows 10 双击绿色版没反应通常是缺 WebView2 运行时，见上文「系统要求」。

## 快捷键

macOS 上 `Ctrl` 一律换成 `Cmd`（代码里两者等价处理）。

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl+T` | 新建会话 |
| `Ctrl+W` | 关闭当前标签，连带断开该标签的 SSH 会话 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 按顺序切到下一个 / 上一个标签（到头绕回去） |
| `Alt+1`…`Alt+9` | 直达第 N 个标签 |
| `Ctrl+Shift+F` | 聚焦搜索：左列展开时是左列那棵树，左列收起时跳到主机库（`Ctrl+F` 仍是终端内查找） |
| `Ctrl+J` | 收起 / 展开右侧工具面板（监控 / 转发 / 服务日志 / 日志 / 传输 / 网络共用） |
| `Ctrl+Shift+B` | 收起 / 展开左列（会话树 + 文件区）。不用 `Ctrl+B`：readline 与 vim 都拿它当前缀键 |
| `Ctrl+Enter` | 在「批量执行」页执行当前命令 |
| `Ctrl+F` | 在终端回滚缓冲里查找（工具栏放大镜同效） |
| `Ctrl+Shift+C` | 复制选区 |
| `Ctrl+Shift+V` | 粘贴 |
| `Ctrl+C` | 有选区时复制；无选区时按终端惯例发送中断 |
| `Esc` | 关闭新建 / 编辑会话、设置等弹窗；收起窄窗里打开的那个浮层（两块互斥，一次只收一个）；查找框、右键菜单各自响应同一个键 |
| 中键点标签 | 关闭该标签（同 `Ctrl+W`） |
| 拖动标签 | 左右换位，顺序只活在这次运行里 |
| `Tab` / `Enter` | 主机库的分组标题与主机行、SFTP 两栏的文件行都能拿到焦点：`Enter` 折叠标题 / 连接主机 / 进入目录或预览。左列那棵树另有自己的方向键：`↑↓` 走行、`←→` 收起/展开或进出层级、`F2` 编辑 |
| `←` / `→`（页签聚焦时） | 在右侧工具面板的六个页签间切换，`Home` / `End` 到首尾 |
| 滚轮（标签栏） | 横向滚动标签，切标签会自动滚入可视区 |
| 双击面板边界 | 该面板宽度回到默认值 |

## 目录结构

前端分四层，依赖方向单一：`components` → `stores` / `api` → `types`，没有反向 import。

```
design-system/          设计令牌（tokens.css / glass.css）
src/
  main.ts               挂载入口，按顺序引入设计令牌与全局样式
  App.vue               主网格（56 / 1fr / 280–760，行 40 / 1fr / 24）
  types/index.ts        前后端共享类型（SessionMeta / RemoteEntry / TransferTask / ForwardRule…）
  api/                  Tauri 命令与插件的前端薄封装（46 个命令），命令名与参数名只出现在这里
    ssh.ts sftp.ts forward.ts sysmon.ts ports.ts session.ts sessionlog.ts credential.ts
    local.ts localterm.ts osprobe.ts logtail.ts updater.ts
  stores/               状态与行为，全部单向依赖 state.ts
    state.ts            唯一的 reactive 单例
    persist.ts          localStorage 读写（主题 / 字体 / 脚本 / 快捷命令 / 历史 / 事件日志）
    ui.ts               主题、字体、登录脚本、面板开关
    session.ts          会话列表与标签，连接状态按标签镜像到 store.conn；系统信息回写
    quick.ts            快速连接：已有会话直接开，临时会话按凭据决定自动连还是停在密码框
    sessionlog.ts       自动会话日志：是否记录、文件名、录制中标记
    workspace.ts        标签 / 分屏 / 所在页面的恢复与持久化
    groups.ts           分组目录：空目录持久化、同级手动顺序、目录级移动 / 改名 / 解散
    sftp.ts             远端目录浏览与上传下载发起
    forward.ts          端口转发规则（-L / -D / -R）的镜像、持久化与操作
    sysmon.ts           资源采样轮询，仅在监控页可见时运行
    ports.ts            端口占用扫描，进面板拉一次、之后 10 秒一轮
    firewall.ts         防火墙探测（30 秒一轮）与「这个端口放行了吗」的判断
    transfer.ts         sftp:progress 事件入口与速度估算
    transferQueue.ts   传输队列持久化、暂停 / 继续、重试与取消
    eventlog.ts         应用事件日志（内存 + 落盘，保留最近 300 条）
    logtail.ts          服务日志跟读（文件 / journalctl）
    credential.ts       系统凭据库
    format.ts           大小 / 速度 / 时间格式化
  store.ts              兼容层，仅 `export * from "./stores"`
  utils/error.ts        统一错误文案（AppError → 可读消息）
  utils/quickconnect.ts 快速连接地址解析：user@host[:port]、ssh://、IPv6 方括号与校验
  utils/bytes.ts        base64 → 字节、按编码标签建 TextDecoder
  utils/encoding.ts     终端字符集的候选清单与标签归一（空值 / 非法标签退回 UTF-8）
  utils/transfer.ts     传输进度与状态标签（抽成纯函数，便于脱离组件单测）
  utils/virtual.ts      虚拟滚动的可视区间计算（空表、滚到底、不足一屏都有用例）
  utils/hostTree.ts     左列窄树的行构建：分组行 + 主机行拍平、折叠、搜索拍平、最近连接
  composables/
    useResizer.ts       分隔条拖拽：pointer + rAF 节流，尺寸写 CSS 变量并记到 localStorage
    useVirtualList.ts   定高行虚拟滚动：只渲染可视区，滚动时只改 transform
    useFocusTrap.ts     弹窗焦点圈定：Tab 在弹窗内循环，打开聚焦 `[data-autofocus]` 或首个可聚焦元素，关闭时焦点还给原处
  styles/app.css        全局布局、原子类、状态圆点
  styles/modal.css      弹窗外壳的公共类：遮罩 + 玻璃/实心卡片（含面板级 modal-mask-pane），尺寸层级由 ModalDialog 传入
  assets/os/            各发行版的官方彩色 SVG（构建时内联，不运行时请求 CDN）
  components/
    TitleBar.vue        自绘标题栏 + 标签条 + 窗控
    ActivityBar.vue     左侧导航（图标 + 文字，窄窗回落成图标条）
    TerminalPane.vue    多标签容器：每标签一份 TerminalView，切标签只改可见性
    HostsBoard.vue      主机库：管理会话的那一页，分组铺成表格（标题行 + 色条 + 计数），可搜索 / 折叠 / 编辑 / 删除 / 拖拽归组 / 点一行直连
    WelcomeBoard.vue    终端的空状态：快速连接 + 四个常用入口 + 最近连接，不再摆第二棵分组树
    HostSidebar.vue     左列外壳：上半区会话树、下半区 SFTP，中间一条可拖的横缝
    HostTree.vue        左列里的窄版会话树（分组折叠、拖进拖出、点击即连、铅笔跳编辑）
    TerminalView.vue    单个标签的终端外壳，只做装配与会话→表单回填
    ToolPanel.vue       右侧工具面板：六个页签共用一套行高与边界
    SftpPane.vue        SFTP 面板外壳（嵌在左列下半区，compact 模式禁双栏）
    TransferDrawer.vue  传输队列（由 ToolPanel 托管，隐藏自己的标题）
    StatusBar.vue       状态栏（含 CPU / 内存缩略指标）
    NewSessionDialog.vue 新建 / 编辑会话
    SettingsDialog.vue  设置外壳（左栏导航 + 切页）
    settings/           设置三页（外观 / 登录 / 数据）与共用样式
    sftp/               SFTP 子组件与三个 composable（路径条、文件操作、拖拽）、文本预览、端口转发面板
    sys/                资源卡片、SVG 圆环、每核负载、分区表、网络走势
    ports/              端口占用 + 防火墙两个子视图（同一个「网络」页）
    logs/               事件日志页、服务日志页
    terminal/           终端子组件与五个 composable（xterm 实例、连接、菜单、搜索、拖拽）
    common/             ModalDialog（统一弹窗外壳：遮罩 / Esc / 焦点圈定）、ConfirmDialog（应用内确认）、OsIcon / osGlyphs / osBadge（系统图标与品牌色）
src-tauri/
  src/main.rs           二进制入口，调用 lib::run
  src/lib.rs            应用装配与命令注册
  src/config.rs         超时、分块大小、PTY 默认值等常量
  src/error.rs          AppError（thiserror 派生）+ 手写序列化契约
  src/events.rs         EventSink 端口与事件负载
  src/adapters/         EventSink 的 Tauri 实现，唯一接触 AppHandle 的地方
  src/commands/         47 个命令的薄壳，按领域拆成十余个文件
  src/domain/           ssh（含 forward / proxy / sftp）/ sysmon / ports / firewall /
                        sessions / creds / localfs / localterm / sessionlog / osprobe /
                        logtail，纯逻辑、可单测
```

Rust 侧分层的关键约束：`domain/` 里不允许出现 `tauri::`，事件通过 `EventSink` 端口回调，由 `adapters/tauri_sink.rs` 注入。这样领域逻辑能脱离 Tauri 单测（`cargo test --lib`）。

## 配置与数据位置

应用自己只写下面这些，其余交给系统。

| 内容 | 路径 | 说明 |
| --- | --- | --- |
| 会话 | `%APPDATA%\CoreTerm\sessions.json` | 主机、端口、用户名、认证方式、私钥路径、终端字符集、识别到的系统；勾了「记住密码」也只有 `savePassword` 布尔，没有密码本身 |
| 已知主机 | `%APPDATA%\CoreTerm\known_hosts` | OpenSSH 兼容格式，可直接 `ssh-keygen -F <host>` 查；确认新指纹后写这里。查找时同时读系统 `~/.ssh/known_hosts`（只读，不改它） |
| SSH 密钥 | `%APPDATA%\CoreTerm\keys\` | 「设置 → 密钥」生成的私钥与同名 `.pub`；私钥不会出现在界面上 |
| 会话日志 | `%APPDATA%\CoreTerm\logs\` | 开了「自动记录」的会话每次连接写一个 `<会话名>-YYYYMMDD-HHMMSS.log`，原始字节（含颜色）；默认不自动清理，可在设置里设保留份数 |
| 工作区 | localStorage `coreterm.workspace` | 标签 id、顺序、分屏方向、当前页面；localStorage 不可用就退化成「不恢复」，不影响启动 |
| 密码 | 系统凭据库 | 服务名 `CoreTerm`，账号为 `用户名@主机:端口`；Windows 凭据管理器 / macOS 钥匙串 / Linux Secret Service，按当前登录用户加密 |
| 界面偏好 | WebView 的 localStorage | `coreterm.uiTheme`、`coreterm.termTheme`、`coreterm.termFont`、`coreterm.osIconBrand`、`coreterm.loginScript`、`coreterm.layout`、`coreterm.logs` 等 |

两点需要留意：

- 目前 macOS / Linux 上路径用的是 `~/CoreTerm/`，不是平台惯例的 `~/Library/Application Support` 与 `~/.local/share`——实现里只读 `APPDATA`，取不到就回退 `$HOME`。要迁移到系统标准目录，改 `sessions.rs` 的 `base_dir()` 一处即可，历史文件需要手动搬。
- 设置面板的「数据」页可以一键清除全部凭据，但不会删除 `sessions.json`，会话本身保留。

## 自动更新

设置面板「数据 → 关于」里的「检查更新」读取
`https://github.com/qbbyte/CoreTerm/releases/latest/download/latest.json`，
下载安装包后先用内置公钥验签，验签不过不会安装。

发布侧（`.github/workflows/release.yml`）的配置步骤：

1. 生成密钥（只做一次）：

   ```bash
   npm run tauri signer generate -w ~/.tauri/coreterm.key
   ```

   Windows PowerShell 用 `-w "$env:USERPROFILE\.tauri\coreterm.key"`。
2. 把生成的 `.key.pub` 内容填进 `src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`。
   仓库里已经填好一把；换密钥时公钥与私钥必须成对更新。
3. 在仓库 Secrets 里加两项：

   | Secret | 值 |
   | --- | --- |
   | `TAURI_SIGNING_PRIVATE_KEY` | 私钥文件内容（整段）；也可以是私钥文件路径 |
   | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | 私钥口令；生成时没设口令就留空 |

4. 推 `v*` tag。CI 检测到私钥后自动加 `--config src-tauri/tauri.updater.conf.json`
   （打开 `createUpdaterArtifacts`），产出各平台安装包的 `.sig` 与 `latest.json`，
   并把 Release 直接发布（不是草稿）—— `releases/latest/download/latest.json`
   只认已发布的 Release。

没有配置私钥时，工作流照旧出普通安装包，只是没有更新通道；本地 `npm run tauri:build`
也不会因为缺少签名密钥而失败。私钥丢了就无法再给已发布的版本发更新，只能换一把新的
并让用户重装，所以要把 `coreterm.key` 备份好。

## 质量校验

每次推送到 `main` 或提 PR 都会跑 GitHub Actions（`.github/workflows/ci.yml`），两个作业并行：

| 作业 | 平台 | 内容 |
| --- | --- | --- |
| 前端 | Ubuntu | `npm ci` → `prettier --check .` → `eslint . --max-warnings 0` → `vue-tsc --noEmit` → `vitest run` → `vite build` → `node scripts/check-bundle-size.mjs` |
| Rust | Windows | 先构建前端（`generate_context!` 编译期要求 `dist` 存在）→ `cargo fmt --all -- --check` → `cargo clippy --all-targets -- -D warnings` → `cargo test --lib` |

clippy 在 `Cargo.toml` 的 `[lints]` 里开了 pedantic 全档，CI 再加 `-D warnings`，警告直接算失败；前端由 ESLint（JS / TypeScript / Vue 推荐集）与 Prettier 把风格与常见错误挡在门外，`npm run format` 可一键统一格式。

产物体积守卫（`npm run size`）按 gzip 后 JS 总量算账，当前预算 320 KB：改 `scripts/check-bundle-size.mjs` 的默认值或临时用 `BUNDLE_BUDGET_KB=350 npm run size` 放宽。依赖更新与安全公告由 `.github/dependabot.yml` 跟进（npm 每周、Cargo 与 Actions 每月）。

- **Rust 侧 98 项单测**：分段解析、目录遍历、编码探测、SOCKS5 握手、密码与私钥口令的凭据读写、`os-release` 解析与族归纳、日志尾读、本地 pty 起停、会话日志文件名与原始字节落盘、日志按份数清理与跳过录制中文件、`known_hosts` 明文 / 哈希条目匹配、密钥生成与公钥解析、远端 shell 探测与公钥行白名单、目录续传跳过已完成判定、同名目录增量同步的较新判定、跳板每跳认证方式解析、保留两者自动编号命名、限速预约时钟重置、连接级并发槽与 mtime 还原、防火墙三种后端的输出解析（ufw 默认策略与规则、firewalld 免 root 读取、iptables 过滤管理器链、nftables 需 root、一个都没装时的报错）等纯逻辑；领域层不出现 `tauri::`，因此能脱离窗口运行。其中本地 pty 那条会真的起一个 Windows 伪终端，在没有控制台的管道环境（例如被 CI/脚本采集输出）里 `CreatePseudoConsole` 会返回 `0x80070016`，属环境限制而非逻辑失败。
- **前端 187 项单测**：大小 / 速度 / 字节可读化 / 时间格式化、错误文案兜底、base64 解码与非法编码回退、终端字符集标签归一、工作区快照的脏数据校验、传输进度边界（0 字节、传完但对不齐、超量）、传输重试配对与可重试判定（含已取消 / 已中断）、传输预计剩余时间、传输完成通知判定、传输队列持久化的状态归一 / 单任务限速 / 失败文件清单校验、队列拖动排序、上传冲突逐文件策略与只传较新判定、命令广播目标选择与分屏切换、临时标签保存为会话的预填兜底、SFTP 筛选排序与本地路径面包屑、拖拽移动校验（同目录 / 拖进子孙目录 / 同名前缀）、变高行虚拟滚动的可见区间（空列表 / 未滚动 / 滚中间不漂 / 滚到底不越界 / 两端 overscan 夹紧）、品牌色对比度校正、分组树（多级计数、空目录、手动顺序）、快速连接地址解析（端口 / IPv6 / ssh:// / 非法输入）、事件日志落盘的脏数据与上限。有业务价值的计算尽量留在 `utils/`，组件只做装配。

## 已知限制与路线图

### 当前的限制

这些不是 bug，是这一版明确没做的取舍，遇到时不必再花时间排查：

- **资源监控只支持 Linux**，非 Linux 明确显示「不支持」而不填零值。容器内读到的 `/proc/meminfo` 是宿主机视图，暂不做 cgroup 校正。
- **防火墙只看不改，且只看 Linux**：读 `ufw` / `firewalld` / `nftables` / `iptables` 四种后端，Windows 远程主机的防火墙、以及云服务器**安全组**（在云控制台，服务器内部读不到）都不在范围内。ufw 的 `status` 必须 root，普通用户连上去只能看到「需要 root」；firewalld 的只读查询走 D-Bus，不用 root。`nftables` / `iptables` 的规则是表达式，端口状态只标「放行」，认不出来的不标「未放行」——宁可不说，也不给错的结论。
- **快速连接的标签是临时的**：没有名字、分组、私钥等完整配置，不写 `sessions.json`，关标签即消失；要长期保留时在终端工具栏点「保存为会话」收进主机库。
- **主机图标靠 `os-release` + 标记文件识别**：两者都没有的极简系统（scratch、纯 busybox）只能按内核名归到通用 Linux 图标；`almalinux` / `openSUSE` / `Gentoo` / `Manjaro` 仍用单色字形 —— 不是漏做，是找不到能直接内联的官方彩色 SVG 原件（get-icon、dashboard-icons 里没有或只有「徽标 + 文字」的组合标，缩到 15px 只剩一团糊）。
- **端口转发规则不随应用启动而启动** —— 没有连接就没有转发。
- **`-R` 受服务端 `AllowTcpForwarding` 限制**：很多默认配置只允许 `-L`，报错会明确写出远端拒绝监听，不会假装成功。
- **外部编辑器同时只跟踪一个文件**：再点一次会替换掉上一次的跟踪，不会并行回传两份。
- **命令广播只覆盖已连接的终端会话**：没连上的标签不会攒着等连上再发。广播前会按上次勾选的目标发送（首次默认全选当前已连接会话），可在提示条里逐个勾选 / 取消，或一键只发给当前分屏的另一块；目标全部离线 / 取消时广播自动关闭。开关本身不持久化，重启一定是关闭状态。
- **符号链接不跟随**：目录传输时跳过，既避免环，也避免把链接目标当普通文件多复制一份。
- **单次传输上限 20000 个文件**，超出直接中止并提示先打包。
- **传输队列重启恢复依赖原会话**：重启后保留最近 100 条任务记录，已完成的自动跳过，单文件从断点续传；工作区自动重连成功的会话会自动续传对应的「已中断」任务，没法自动认证的会话需要先手动连上再点继续 / 重试。每条连接最多同时传输 3 个任务，超出的任务会排队等待并发槽。目录续传默认以「目标同名同大小且无 `.coreterm-part` 临时文件」判定为已完成，不校验哈希；如需更强保证，可在设置里开启「完成后 SHA-256 校验」，此时跳过前会先比对内容，不一致就重新传输，单文件传输完成也会回读校验。权限与 mtime 还原是尽力而为：远端 `setstat` 被拒绝时只忽略属性写入、不把已完成文件判失败；Windows 本地文件只还 mtime，不还原 unix 权限位；属主（uid / gid）不随传输还原。
- **空目录只保留手动建过的那部分**：目录若是从主机推导出来的（比如手填分组带出来的），最后一台主机移走后它仍会消失，不会自动转成空目录；想要留住就先手动建一次。
- **会话包导出可以按分组挑**：导出时能勾掉不需要的分组，包里只留勾中的主机与对应的已存密码；导入仍然是「已存在就跳过」，同名不同地址的会话会被当作不同主机建两条，不做合并。
- **终端字符集按会话手选，不做自动探测**：终端是持续流，没有文件头可嗅，前几个字节猜错就是整屏乱码且回退不及；默认 UTF-8，连 GBK / Big5 的老系统时在状态栏切一次，值会跟着会话记住。
- **会话日志默认不限制份数、只记终端输出**：每次连接都会新建一个文件（重连也算一次），默认不限份数，需要时在设置 → 数据里设保留上限或手动清理；记的是 PTY 输出，SFTP 操作、批量执行这类不经过终端的动作不在里面。
- **工作区只恢复布局，不恢复终端屏幕**：回滚缓冲与滚动位置都不存，恢复出来的标签是干净的新连接（自动重连的也是）；要回看历史内容请看 `logs` 目录里的会话日志。
- **本地终端不进 `sessions.json`**：它没有地址与凭据，主机库与「会话包」导出里都不会出现；重启后靠工作区记录按原来的 shell 重建，历史输出不留。
- **SFTP 权限只能改数字 `uid` / `gid`**：服务端不返回用户名时没法按名字填；`setstat` 本身不带名字解析。
- **macOS 包未签名未公证**，首次打开需要右键「打开」或去掉隔离属性。
- **自动更新依赖仓库 Secrets 里的签名私钥**：没配私钥的构建不会产出 `latest.json`，应用内检查更新会失败并显示原因（见「自动更新」一节）。

### 路线图

按「用户感知 ÷ 工作量」排的，前面的优先：

1. X11 转发。

有意不做：内置 SFTP 编辑器、Docker / K8s 面板、集群批量管理、插件系统。定位是轻量的一体化客户端，不是运维平台。

## 许可

[MIT](LICENSE)
