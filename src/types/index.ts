/**
 * 前后端共享的类型。
 *
 * 字段名以 Rust 侧 serde 实际输出为准：多数结构体带 `rename_all = "camelCase"`，
 * `ConnectResult` 没加，所以仍是 snake_case（`session_id`），不要"顺手"改名。
 */

export type ConnStatus = "offline" | "connecting" | "online" | "error";

export type TermTheme = "dark" | "light";

/** 界面主题：只换颜色令牌，终端配色是另一个开关（termTheme） */
export type UiTheme = "light" | "solarized" | "dark" | "night";

export type TransferDirection = "up" | "down";

export type TransferStatus = "running" | "paused" | "done" | "failed" | "cancelled" | "interrupted";

export interface SessionMeta {
  id: string;
  name: string;
  group: string;
  host: string;
  port: number;
  user: string;
  /** 是否把密码存入系统凭据库 */
  savePassword?: boolean;
  /** 认证方式：password（默认）| key | agent（系统 ssh-agent） */
  authType?: "password" | "key" | "agent";
  /** 私钥认证时的私钥文件路径 */
  keyPath?: string;
  /** 连接途径：不填等于直连 */
  proxy?: ProxyConfig | null;
  /** 连接建立后自动开启的转发规则（`-L` / `-D` / `-R`） */
  forwards?: ForwardRule[];
  /**
   * 远端系统族（连上后探测一次写入，用于列表图标）。
   * `ubuntu | debian | redhat | arch | alpine | suse | macos | bsd | linux | unknown`
   */
  os?: string;
  /** 远端系统的原始标识（`os-release` 的 `ID`，如 `rocky` / `opensuse-leap`），用于取品牌图标 */
  osDistro?: string;
  /** 远端系统的完整名称，例如 `Ubuntu 24.04.1 LTS` */
  osName?: string;
  /**
   * 会话类型：ssh（默认）| local（本机 shell，没有远端地址）|
   * container（进容器的交互会话，借用宿主机会话的连接，见 stores/containers.ts）
   */
  kind?: "ssh" | "local" | "container";
  /** 容器会话：借用哪条宿主机会话的连接（sessionId，不落盘） */
  containerHostId?: string;
  /** 容器会话：容器名 */
  containerName?: string;
  /** 容器会话：宿主机会话的名字，标题栏里说清「哪台机器上的哪个容器」 */
  containerHostName?: string;
  /** 本地终端的 shell 标识：`pwsh` / `powershell` / `cmd` / `wsl:Ubuntu` / `/bin/zsh` */
  localShell?: string;
  /**
   * 终端字符集（WHATWG 标签）：`utf-8`（默认）/ `gbk` / `big5` …
   *
   * 按会话存而不是全局：连老系统时同一份字节要按 GBK / Big5 解，
   * 而别的机器仍是 UTF-8，只能一条会话一个值。
   */
  encoding?: string;
  /**
   * 连上后是否自动把终端输出记到文件。
   *
   * 不填表示跟随设置里的默认值 —— 不能落成 `false`，否则用户后来打开的
   * 全局默认对老会话永远不生效。
   */
  autoLog?: boolean;
  /** 星标：主机库排序时的第一优先级，连不连都置顶 */
  starred?: boolean;
  /** 连上后把本机 ssh-agent 转发给远端（等价 `ssh -A`） */
  forwardAgent?: boolean;
}

/** 本机可选 shell（`local_shells` 的返回项） */
export interface LocalShellOption {
  id: string;
  label: string;
  /** 是不是 WSL 发行版 */
  wsl: boolean;
}

/**
 * 连接途径。
 *
 * - `socks5`：先连代理，再从代理里连目标；只支持无认证代理
 * - `jump`：单跳板机（老数据仍用它），密码可存系统凭据库
 * - `chain`：多跳跳板链，`hops[0]` 最外一层，依次往里穿
 */
export type ProxyConfig =
  | { kind: "direct" }
  | { kind: "socks5"; host: string; port: number }
  | {
      kind: "jump";
      host: string;
      port: number;
      user: string;
      /** 跳板机私钥路径；为空则用密码 */
      keyPath?: string;
      /** 私钥口令（加密私钥才需要） */
      keyPassphrase?: string;
      /** 跳板机密码：只在连接时内存里带，不写进 sessions.json */
      password?: string;
      /** 是否把跳板机密码存入系统凭据库 */
      savePassword?: boolean;
      /** 这一跳的认证方式；缺省继承目标会话 */
      authType?: HopAuthType;
    }
  | { kind: "chain"; hops: HopConfig[] };

/** 跳板每一跳的认证方式：继承目标会话 / 密码或键盘交互 / 私钥 / 系统 ssh-agent */
export type HopAuthType = "inherit" | "password" | "key" | "agent";

/** 跳板链的一跳，字段与单跳板机同构 */
export interface HopConfig {
  host: string;
  port: number;
  user: string;
  keyPath?: string;
  keyPassphrase?: string;
  /** 只在连接时内存里带，不写进 sessions.json */
  password?: string;
  savePassword?: boolean;
  authType?: HopAuthType;
}

/** 逐跳连接测试的一个阶段 */
export interface ProbeStage {
  label: string;
  ok: boolean;
  detail: string;
}

export interface ProbeResult {
  ok: boolean;
  stages: ProbeStage[];
  error: string | null;
}

/** `~/.ssh/config` 里的一个 Host 块，来自 `ssh_config_scan`。 */
export interface SshHost {
  alias: string;
  hostName: string;
  user: string;
  port: number;
  /** 已展开成绝对路径的 IdentityFile，空串表示没配 */
  identityFile: string;
  /** 原样的 ProxyJump，形如 user@bastion:2200 */
  proxyJump: string;
  /** 原样的 ProxyCommand；这一版不导入，只用于提示 */
  proxyCommand: string;
}

/** `ssh_config_scan` 的返回值。 */
export interface SshConfigScan {
  hosts: SshHost[];
  warnings: string[];
  /** 实际读取的配置文件路径 */
  path: string;
}

/** 端口转发类型：本地固定目标 / 动态（SOCKS5）/ 远程（`-R`，监听在远端） */
export type ForwardKind = "local" | "dynamic" | "remote";

/** 一条转发规则；`id` 由后端生成，前端新建时留空 */
export interface ForwardRule {
  id: string;
  kind: ForwardKind;
  /** 监听地址：本地/动态是监听在本机，远程是监听在远端；默认 127.0.0.1 */
  bindHost: string;
  bindPort: number;
  /** 目标：前两种是远端目标，远程转发是本机目标；动态转发为空 */
  destHost: string;
  destPort: number;
}

/** 快捷命令片段：点一下把命令插到当前提示符后，不自动执行 */
export interface Snippet {
  id: string;
  name: string;
  command: string;
}

/** `ssh_connect` 的入参，对应 Rust 的 `ConnectOpts`（camelCase）。 */
export interface ConnectOptions {
  host: string;
  port: number;
  user: string;
  password: string;
  keyPath?: string | null;
  keyPassphrase?: string | null;
  /** 走系统 ssh-agent 认证；为真时忽略 password 与 keyPath */
  useAgent?: boolean;
  /** 连上后把本机 ssh-agent 转发给远端（`ssh -A`） */
  forwardAgent?: boolean;
  acceptFingerprint?: string | null;
  cols?: number;
  rows?: number;
  /** 连接途径；不传等于直连 */
  proxy?: ProxyConfig | null;
  /** 发起连接的标签 id：认证提问要弹回这个标签，不参与连接本身 */
  clientId?: string;
  /**
   * 要记会话日志时传文件名主干（会话名 + 时间戳）；不传就不记录。
   *
   * 由后端在建立 PTY 时就把文件开好 —— 提示符与登录 banner 是最早的几个数据包，
   * 等连上之后再补一条命令会漏掉开头。
   */
  logName?: string | null;
}

/** `app:notice` 事件：后端推来的一条应用级提示，前端直接写进事件日志 */
export interface AppNotice {
  level: "info" | "warn" | "error";
  /** 事件日志里的分类名，如 `ForwardAgent` */
  scope: string;
  text: string;
}

/** `auth:prompt` 事件里的一条问题 */
export interface AuthPromptItem {
  text: string;
  /** 为假时按密码框渲染（验证码也不该明文回显） */
  echo: boolean;
}

/** `auth:prompt` 事件：服务端要求输入一次性口令 / 二次验证 */
export interface AuthPrompt {
  /** 回答时原样带回的票据 */
  requestId: string;
  /** 发起连接的标签 id；批量执行等无标签场景为空串 */
  clientId: string;
  host: string;
  port: number;
  user: string;
  /** 服务端给的提示名，通常是 "password" / "Verification code" */
  name: string;
  instructions: string;
  prompts: AuthPromptItem[];
}

/** `ssh_connect` 的返回值，Rust 侧未做 rename，字段是 snake_case。 */
export interface ConnectResult {
  session_id: string;
  banner: string;
  fingerprint: string;
  /** 实际开始记录的日志文件；没开记录或开文件失败时为 null */
  log_path?: string | null;
}

/** 容器列表里的一条（`docker ps` 的一行） */
export interface Container {
  id: string;
  name: string;
  image: string;
  /** running / exited / created / paused … */
  state: string;
  /** `Up 3 hours` / `Exited (0) 2 days ago` */
  status: string;
  /** `0.0.0.0:8080->80/tcp`，没有映射时为空串 */
  ports: string;
}

export interface ContainerList {
  /** docker 可用（装了、在跑、有权限）；不可用时界面整块收起来 */
  available: boolean;
  items: Container[];
  error: string;
}

/** 体检里的一项：`level` 只用 ok / warn / bad / unknown 四值 */
export interface CheckItem {
  id: string;
  level: "ok" | "warn" | "bad" | "unknown";
  title: string;
  detail: string;
  /** 出问题时怎么办；正常时为空串 */
  hint: string;
}

export interface Checkup {
  items: CheckItem[];
  /** warn + bad 的条数 */
  issues: number;
  note: string;
}

export interface RemoteEntry {
  name: string;
  path: string;
  dir: boolean;
  link: boolean;
  size: number;
  /** unix 秒，0 表示服务端未提供 */
  mtime: number;
  perm: string;
}

/** 远端属性快照（权限对话框）：mode 已去掉文件类型位，只留低 12 位 */
export interface RemoteAttrs {
  path: string;
  mode: number;
  uid: number;
  gid: number;
  user: string;
  group: string;
  dir: boolean;
}

/** 远端文本文件的一块内容：按 next 继续取，直到 eof */
export interface FileChunk {
  path: string;
  name: string;
  /** 远端真实大小，0 表示服务端没给（只能靠 eof 判断读完） */
  size: number;
  /** 本块起点 */
  offset: number;
  /** 本块实际返回的字节数（原始字节，未按字符边界对齐） */
  read: number;
  /** 下一块起点 */
  next: number;
  eof: boolean;
  /** 是否判定为二进制，此时 bytes 为空 */
  binary: boolean;
  /** 内容编码的 WHATWG 标签：UTF-8 / GBK / Big5 / Shift_JIS …，首块由后端探测 */
  encoding: string;
  /** 原始字节的 base64，由前端 TextDecoder 流式解码 */
  bytes: string;
}

/** 预览面板持有的累计状态：text 是已解码的全部内容 */
export interface FilePreviewState {
  path: string;
  name: string;
  size: number;
  next: number;
  eof: boolean;
  binary: boolean;
  /** 整份文件统一的解码编码，首块探测后固定 */
  encoding: string;
  text: string;
  /** 已加载字节数 */
  loaded: number;
  /** 下一块请求进行中 */
  loadingMore: boolean;
}

export interface SftpStatus {
  ready: boolean;
  cwd: string;
  error: string | null;
}

export interface TransferTask {
  id: string;
  name: string;
  dir: TransferDirection;
  target: string;
  size: number;
  transferred: number;
  /** 本任务的文件数：单文件为 1，整目录为递归后的总数 */
  files: number;
  /** 已传完的文件数 */
  doneFiles: number;
  /** 前端按时间差算出的瞬时速度，字节/秒 */
  speed: number;
  status: TransferStatus;
  error?: string;
  /** 任务独立限速（字节/秒），0 或未设置表示跟随全局限速 */
  limit?: number;
  /** 目录任务中失败的文件明细，可逐个重试 */
  failedFiles?: FailedFile[];
  /** 发起该任务的稳定会话配置 id（标签 id），重启后据此找回会话连接 */
  sessionId?: string;
  /** 会话显示名，仅用于界面提示 */
  sessionName?: string;
  /** 该任务的单个顶层来源路径（上传为本地绝对路径，下载为远端绝对路径） */
  source?: string;
  /** 创建时间戳（毫秒） */
  createdAt?: number;
}

/** 目录任务中单个失败文件的可重试信息。 */
export interface FailedFile {
  name: string;
  error: string;
  source: string;
  targetDir: string;
}

/** `sftp:progress` 事件的 payload。 */
export interface TransferProgressEvent {
  tid: string;
  name: string;
  dir: TransferDirection;
  target: string;
  size: number;
  transferred: number;
  files: number;
  doneFiles: number;
  status: TransferStatus;
  error: string | null;
  failedFiles?: FailedFile[];
}

export interface CredentialResult {
  password: string;
  found: boolean;
}

/** 一把 SSH 密钥（只带公钥，私钥内容不会出现在前端）。 */
export interface SshKeyInfo {
  /** 文件名，如 `id_ed25519` */
  name: string;
  privatePath: string;
  publicPath: string;
  /** OpenSSH 一行格式公钥 */
  publicKey: string;
  /** `SHA256:...` 指纹 */
  fingerprint: string;
  /** 是否在应用自己的密钥目录里 */
  managed: boolean;
}

export interface LocalFileInfo {
  path: string;
  name: string;
  size: number;
  dir: boolean;
  exists: boolean;
  /** 最后修改时间（毫秒）；外部编辑器回传靠它判断文件是否被保存过 */
  mtime?: number;
}

/** 本地目录的一项（SFTP 双栏的「本机」侧） */
export interface LocalEntry {
  path: string;
  name: string;
  size: number;
  dir: boolean;
  mtime: number;
}

export interface TermFont {
  family: string;
  size: number;
}

/** 上传时远端已存在的同名条目及双方元数据，供冲突弹窗按文件选择处理方式。 */
export interface ConflictInfo {
  name: string;
  localPath: string;
  localDir: boolean;
  localSize: number;
  /** unix 秒；0 表示取不到 */
  localMtime: number;
  remotePath: string;
  remoteDir: boolean;
  remoteSize: number;
  remoteMtime: number;
  /** 同名目录内部还会撞上的同名文件数（最多扫描 1000 个） */
  nestedConflicts: number;
  /** 其中本地较新或大小不同的文件数 */
  nestedNewer: number;
  /** 目录内文件超过扫描上限，nestedConflicts 只是下限 */
  nestedLimited: boolean;
}

/** overwrite 覆盖；skip 跳过；keep 保留两者；newer 仅用于同名目录增量合并 */
export type ConflictChoice = "overwrite" | "skip" | "keep" | "newer";

/** 上传时发现同名条目，等用户按文件决定覆盖、跳过或保留两者。 */
export interface PendingUpload {
  paths: string[];
  conflicts: ConflictInfo[];
}

/** 后端 `AppError` 序列化后的形状（见 src-tauri/src/error.rs）。 */
export interface ErrorPayload {
  kind: "other" | "notConnected" | "hostKeyUnknown" | "hostKeyMismatch" | string;
  message: string;
  host?: string;
  port?: number;
  fingerprint?: string;
  keyType?: string;
  storedFingerprint?: string;
}

/** 单个挂载点的占用，单位字节。 */
export interface DiskStat {
  /** 设备名，`/dev/sda1`、`overlay`、`/dev/mapper/vg-root` */
  fs: string;
  mount: string;
  total: number;
  used: number;
  avail: number;
}

/** 顶层进程；`cpu` / `mem` 是 `ps` 给的原值（百分比，一位小数）。 */
export interface ProcStat {
  pid: number;
  name: string;
  cpu: number;
  mem: number;
}

/**
 * `sysmon_snapshot` 的返回值。
 *
 * 全部都来自远端 `/proc` 的真实读数；`supported` 为 false 表示这台主机
 * 不是 Linux（或没有 `/proc`），此时其余字段没有意义。
 */
export interface SysStats {
  supported: boolean;
  reason: string;
  uptimeSecs: number;
  /** 1 / 5 / 15 分钟平均负载 */
  load: [number, number, number];
  /** CPU 占用百分比 0–100 */
  cpuPct: number;
  /** 每个逻辑核心的占用百分比，下标即 cpu0、cpu1… */
  corePct: number[];
  cores: number;
  memTotal: number;
  memUsed: number;
  /** MemAvailable：应用还能拿到的量 */
  memAvail: number;
  /** page cache + buffers，可回收的那部分 */
  memCached: number;
  swapTotal: number;
  swapUsed: number;
  disks: DiskStat[];
  /** 网卡收发速率，字节/秒；首次采样为 0 */
  netRx: number;
  netTx: number;
  /** 开机以来累计收发字节数（不含回环） */
  netRxTotal: number;
  netTxTotal: number;
  procs: ProcStat[];
}

/** 一条监听端口的占用记录。 */
export interface PortEntry {
  /** tcp / tcp6 / udp / udp6 */
  proto: string;
  /** 绑定地址，通配统一成 `*` */
  addr: string;
  port: number;
  /** LISTEN / UNCONN */
  state: string;
  /** 进程名；无权限或拿不到时为空 */
  process: string;
  /** 0 表示未知 */
  pid: number;
}

/** `port_list` 的返回值。 */
export interface PortList {
  entries: PortEntry[];
  /** 实际使用的命令：ss / netstat；空串表示两者都没有 */
  source: string;
  /** 进程名是否因权限不足而缺失 */
  limited: boolean;
  error: string;
}

/** 一条防火墙规则。四个后端的写法差别很大，这里只收敛出界面能对齐的几列。 */
export interface FirewallRule {
  /** allow / deny / reject / limit / drop / log / rule */
  action: string;
  /** 端口、端口段、服务名，或 nft/iptables 的原始表达式 */
  target: string;
  /** tcp / udp / any */
  proto: string;
  /** 来源：Anywhere 或网段；拿不到时为空 */
  from: string;
  /** firewalld 的区域名，其余后端为空 */
  zone: string;
  /** 原始行（ufw 注释、rich rule、nft 表达式） */
  comment: string;
}

/** `firewall_status` 的返回值。 */
export interface FirewallStatus {
  /** ufw / firewalld / nftables / iptables / none */
  backend: string;
  /** 远端装了哪些后端 */
  installed: string[];
  active: boolean;
  /** 入方向默认策略：deny / allow / reject / drop */
  defaultIncoming: string;
  defaultOutgoing: string;
  defaultZone: string;
  rules: FirewallRule[];
  /** 装了但没权限读：ufw 常态，firewalld 不用 root */
  needRoot: boolean;
  /** 规则达到行数上限，只显示了前一部分 */
  truncated: boolean;
  error: string;
  /** 主后端之外还有多少条裸 iptables 直连规则 */
  rawRules: number;
  /** 一句话结论 */
  note: string;
}

/** 一条监听端口相对防火墙的处境 */
export type PortPolicy = "" | "open" | "limited" | "blocked";

/** 一次 `exec` 通道的结果（批量执行用，不占终端、也不建 PTY） */ export interface ExecOutput {
  stdout: string;
  stderr: string;
  /** 远端 shell 给出的退出码；拿不到时为 -1 */
  exitCode: number;
}

/** 批量执行里单台主机的状态与结果 */
export interface BatchResult {
  /** 会话 id，同一台主机可能被重复执行，所以还要配一个运行期 key */
  key: string;
  sessionId: string;
  name: string;
  host: string;
  user: string;
  status: "queued" | "running" | "ok" | "fail";
  /** 毫秒；没跑完时为 0 */
  durationMs: number;
  exitCode: number;
  stdout: string;
  stderr: string;
  error: string;
}
