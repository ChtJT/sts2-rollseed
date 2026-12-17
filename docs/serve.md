# 把塔镜作为多人服务运行

一个后台进程可以同时处理多个房间的条件查询。计算只使用 CPU。后台支持 1–4 人原版游戏，浏览器直接读取同一站点的网页和 JSON 接口。8 席模拟专供回环压测，不代表游戏或某款模组支持 8 人。实测数据见[100 房间对照](100-rooms.md)。

## 在一台机器上预览

```sh
./spirelens serve --port 52784
```

打开 http://127.0.0.1:52784/ 。服务默认监听 IPv4 回环地址，Ctrl+C 停止。也可以在源码目录执行 `./scripts/remote-preview.sh SSH别名 52819 serve`，通过 SSH 转发访问开发机。预览脚本会在浏览器的地址片段中带上本机 Steam 的版本标记。

不指定 `serve` 时仍为桌面模式，支持安装检测、可选个人 CPU 线程数，批量搜索仅允许一次一个请求。服务模式不探测服务器上的 Steam 目录。访问者可以选择版本，或在浏览器导入自己电脑的版本文件。

## 接到现有服务

如果自己的 Web 后台与塔镜同机，可直接调用 `http://127.0.0.1:52784/api/search`。一个房间提交一次请求，把该局的角色顺序和所有席位条件放在一起。无需每位玩家各发一次。调用方应当逐行读取结果、保留最近的 `next`，并在玩家取消时关闭上游连接。

```sh
curl --no-buffer -H 'Content-Type: application/json' -H 'X-SpireLens: 1' \
  --data-binary @examples/merchant.json http://127.0.0.1:52784/api/search
```

[完整参数与示例](query.md)适用于桌面和服务两种模式。服务端统一调度线程，请将 `workers` 设为 0 或省略。浏览器用 `GET /api/catalog` 返回的 `service` 读取实际限制。超出单次预算或结果上限时返回 HTTP 400，超过并发上限时返回 HTTP 429。可稍后使用原查询与最近的断点重试。重试时要保留队伍、版本、进度、领取与条件。

| 服务参数 | 默认 | 作用 |
| --- | --- | --- |
| `--threads` | 系统可用 CPU 数减 1，最少 1，最多 16 | 所有房间共享的计算线程总数，可手动指定 1 到 min(可用 CPU 数, 32) |
| `--capacity` | 96 | 同时接收的批量搜索数，范围 1–128 |
| `--max-budget` | 50000000 | 单次请求的扫描颗数上限，最大 100000000 |
| `--max-results` | 20 | 每个请求最多返回多少条，最大 200 |
| `--slice-cpu-ms` | 5000 | 每次请求的计算线程时间预算，1–10000 毫秒 |
| `--slice-wall-ms` | 20000 | 每次请求的实际时间预算，1–30000 毫秒 |
| `--default-version` | 0.115.0 | 网页初始规则。仅影响未指定版本的目录请求，不改变旧版查询 JSON 的语义 |
| `--cache-mb` | 64 | 0–128 MiB。0 关闭种子池、同查询合并和详情缓存，用于纯 CPU 对照 |
| `--cache-file` | 未设置 | 可选种子池快照文件。省略则只驻内存，0 MiB 时不读写 |
| `--origin` | 未设置 | 反向代理的完整 HTTPS 来源，包含非默认端口，不带路径或末尾斜杠 |
| `--bind` | 127.0.0.1 | 可显式指定单个私网 IPv4 地址或 100.64.0.0/10 地址，必须同时设置来源和回源密钥 |
| `--proxy-secret-file` | 未设置 | 回源密钥文件，须指定 HTTPS 来源。服务启动时读取一次 |

客户端省略 `limit`、`budget` 时默认请求 10 条和 10 万颗。若管理员下调上限，客户端应显式填写不超过上限的值。服务使用固定大小的计算线程池。每个搜索同一时刻最多提交一小批计算，繁忙时各房间轮流计算，空闲时同一房间可使用多个线程。读取缓慢的客户端等待网络写入时不会占住计算线程。关闭连接后会停止继续调度。

## 缓存和并发合并

在 `serve` 中，种子池按程序版本、规则目录指纹、游戏构建、完整席位顺序、角色、进阶、指定领取、各席卡牌解锁、进店时机和规范化条件树隔离。可交换的子条件排序去重，原始事件与候选事件保留不同类型。每组保留最多 32 个种子号，按最近访问顺序淘汰，轮换取用。读取时由完整条件重新判定。无命中不写入。指定起点、手动换批和断点续搜只回写新命中。详见[首帧语义](query.md#读取在线搜索进度)。

相同新查询可以共享一次扫描。预算、数量、返回格式和席位分组输出次序也要一致。每个订阅者均占并发名额。共享任务最多保留 512 帧、8 MiB 的回放，后续加入者共享已生成的数据。每个连接的发送队列仅保留两条待发送字符串，写队列连续阻塞 10 秒时停止转发。最后一个连接断开后，当前小批结束即停止。尚未退出的共享任务也受容量上限约束。

种子池使用缓存预算的三分之一。单种分析独立按版本、规则、完整队伍和归一化种子缓存 JSON，最多占预算的一半、32 MiB、5,000 项中的先到上限。以上是缓存计量，线程、传输、分配器和临时快照会占额外内存。单种详情、请求正文、玩家身份和 IP 不写入种子池文件。查询摘要可由已知条件重算，快照应作为私有数据保护。

持久化示例可在服务参数后加 `--cache-mb 64 --cache-file /var/lib/spirelens/seeds.jsonl`。在 systemd 服务中设置以下属性，确保只有一个正式实例写该文件。滚动发布和压测实例省略文件参数。

```ini
[Service]
StateDirectory=spirelens
StateDirectoryMode=0700
UMask=0077
ProtectSystem=strict
```

程序在同一目录独占创建临时文件，写完校验和、同步后原子替换。单个快照不超过 `--cache-mb`，预留新旧两个文件的磁盘空间。读取时校验格式、大小、规则版本和 SHA-256，任一失败从空缓存启动。后台合并写盘，间隔随规模调整为约 1–60 秒，失败时继续提供内存缓存。进程退出前尚未写入的命中可能在重启时丢失，不影响重新搜索。

## 分段、断点和网络

服务按小批计算检查用时。一次请求先达到目标、颗数上限、计算时间或实际时间中的任意一项就返回尾帧。线程时间由 [cpu-time](https://docs.rs/cpu-time/latest/cpu_time/struct.ThreadTime.html) 分别读取后累加，系统不能提供线程计时的情况下取对应计算小批的实际用时。排队只占用实际时间。检查点位于小批之间，可能有一个小批及调度等待的误差。代理写入阻塞或网络延迟也可能让客户端更晚收到尾帧。

网页默认使用精简列表、按需加载详情，每轮自动续搜最多 10 分钟。每段之间随机等待 260–539 毫秒。遇到断线、429 或 502–504 时按指数退避并随机错峰，尊重 `Retry-After`，连续重试最多 4 次。自动续搜超时或点击停止会中止当前 HTTP 请求和等待。服务器未启用 GPU 队列。详见[续搜和耗时粗估](query.md#读取在线搜索进度)。

有可用的 gzip 时，服务器对搜索流使用一个 gzip 数据流，每条进度记录都调用 [flush](https://docs.rs/flate2/latest/flate2/write/struct.GzEncoder.html) 立即送出。首帧包含起点，普通查询的进度间隔约 120 毫秒，精简查询运行半秒后无新结果时约 500 毫秒，繁忙时另计排队。返回 `Vary: Accept-Encoding` 与 `X-Accel-Buffering: no`。支持 `br, gzip` 协商 gzip，单独的 br、空值或 `gzip;q=0` 返回原文。CDN 可能重写协商头，参见 [Cloudflare 的 Accept-Encoding 说明](https://developers.cloudflare.com/fundamentals/reference/http-headers/#accept-encoding)。

地图条件可能需要多次尝试岔路。搜索器限制单颗种子的访问次数，并保留上次确认的断点。完整地图仅在请求分析时返回。含路线的分析会使用同一个 CPU 线程池，独立的分析并发名额覆盖排队与执行时间。断开连接后跳过尚未开始的计算，已在计算的请求在退出时释放名额。

## 通过 HTTPS 提供网页

同一台主机上的反向代理可以转发整个站点。以下示例中的域名需换成自己的域名。

```sh
./spirelens serve --origin https://seeds.example.com --port 52784 \
  --threads 7 --capacity 96 --max-budget 50000000 --max-results 20
```

使用非特权账户运行。按[示例 Nginx 配置](../deploy/nginx.conf.example)设置真实域名、证书和私钥路径，在 Nginx 的 `http` 块中引入，先做配置检查。只对外提供 HTTPS 入口。反向代理需保留原始 Host，关闭响应缓冲以便及时返回搜索进度，并在客户端断开时停止上游请求。参见 [Nginx 反向代理文档](https://nginx.org/en/docs/http/ngx_http_proxy_module.html)及 [HTTPS 配置](https://nginx.org/en/docs/http/configuring_https_servers.html)。

v1.4.0 冷启动使用 `/`、`/ui.js`、`/ui.css`、`/tower.svg` 和 `/api/catalog`。静态脚本和样式由程序合并，服务启动时准备压缩副本。若代理按路径放行，请同时检查新地址和原有静态资源，包括 `/effects.js`、`/drill.js`、`/path.js`、`/map.js`、`/map.css`。所有路径均应走相同的回源认证。升级或回滚后请核对 HTML、脚本、样式与计算接口是否来自同一构建。

示例把搜索、详情、目录和静态文件纳入同一来源配额，每 IP 平均每秒 5 个请求、突发 12 个、同时处理最多 16 个。经 CDN 转发时，仅从已验证的代理地址还原客户端 IP。公司或校园网络中多人可能共用 IP，必要时在入口增加账号配额。参见 [Nginx 请求频率限制](https://nginx.org/en/docs/http/ngx_http_limit_req_module.html)和[连接数限制](https://nginx.org/en/docs/http/ngx_http_limit_conn_module.html)。

**资源限制**　服务读入请求前就为搜索或分析预留名额，正文最大 64 KiB，请求读取和非流式处理的超时为 15 秒。分析并发独立限制为计算线程数的四倍，最少 4、最多 16。续搜、换批和缓存命中同样受限。网页的十分钟续搜窗口只管理单轮交互，多次请求仍可能累积耗时。建议同时监控 429、出站字节、CPU 和磁盘占用，在代理及托管平台设置流量告警和额度保护。单 IP 限制无法覆盖所有分布式来源。参见 [OWASP API4 资源消耗风险](https://owasp.org/API-Security/editions/2023/en/0xa4-unrestricted-resource-consumption/)。

服务检查 Host、存在时的 Origin 和 POST 请求头。任何直接客户端都能填写这些头。需要限制访问者时应在入口配置身份认证。计算服务没有账号、计费、持久队列或跨实例进度存储。导入历史时，原始文件、玩家身份和历史路线留在浏览器内。站点会收到查询所需的设置与种子，包括主动填写并提交的路线前缀、分析参数和角色顺序。建议避免记录请求正文。

## 反向代理和计算节点分开运行

以下示例使用示意地址。将地址换成计算机自己的私网地址。只允许可信代理通过受控的加密私网访问后端端口。不要把端口映射到公网。[Tailscale 地址段](https://tailscale.com/kb/1015/100.x-addresses)内的其他主机也可能访问该端口，需要同时配置访问控制。

```sh
./spirelens serve --bind 100.64.0.20 --port 52784 --origin https://seeds.example.com \
  --proxy-secret-file /etc/spirelens/proxy.secret --threads 3 --capacity 104 \
  --max-budget 50000000 --max-results 10 --slice-cpu-ms 5000 \
  --slice-wall-ms 20000 --default-version 0.115.0
```

用密码学安全的随机源生成 32 字节，并保存为 64 位小写十六进制文本，文件末尾可含一个换行。密钥文件只允许管理员和服务账号读取。代理将相同的值写入 `X-SpireLens-Proxy-Secret`，覆盖访客输入。应在代理服务器上受保护的配置片段中使用 [proxy_set_header](https://nginx.org/en/docs/http/ngx_http_proxy_module.html#proxy_set_header)，覆盖网站和所有 API 路径。保留原始 Host 与浏览器 Origin。不要把密钥交给网页、写入仓库或记录到日志中。更换密钥后同步重启后端和重新加载代理配置。

后端对每个请求都要求恰好一个密钥头，使用 [subtle 的常时间比较](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html)核对相同长度的值。缺失、错误或重复时返回 403。回源鉴权确认代理身份，访客的登录和配额仍由入口负责。正式入口仅接受 1–4 席，`--simulate-eight` 不能绑定私网。

在已有的 Nginx 或 Nginx Proxy Manager 配置中，将清空 `Accept-Encoding` 的指令改成 `proxy_set_header Accept-Encoding $http_accept_encoding;`。在同一层保留所有原有鉴权头、Host 与其他代理头。子级一旦自行配置任意 `proxy_set_header`，就不会继承父级同类指令。对搜索路径保持 HTTP/1.1、`proxy_buffering off`、`proxy_cache off`、`gzip off`，并确保断线能取消上游。验证时要分别检查直连回源的压缩及通过 CDN 后浏览器收到首帧、进度、尾帧的时间。

## 复测

在源码目录运行 `python3 scripts/check-service.py ./target/release/spirelens` 可测试站点隔离、超额拒绝、取消回收、单种分析与多人查询。运行 `scripts/load-test.py` 会单独启动短期回环进程，无法将流量定向到外部站点。模拟进程接受标准人数以及正好 8 个模拟席位，并在八席结果中返回 `simulation: true`。该选项不能和 `--origin` 一起使用。

加 `--proxy` 可用临时密钥核对回源鉴权。加 `--full-capacity` 可连续两次占满默认的 96 个搜索名额，检查第 97 个请求收到 429、单种分析仍然可用以及断开后的名额回收。接入 100 房时需将 `--capacity` 调到至少 100。

用 `python3 scripts/check-cache.py ./target/release/spirelens --threads 3 --rooms 100 --cache-mb 64` 检查版本和席位隔离、合并、断开回收、重启恢复与异常降级。脚本只操作自身创建的回环服务和临时目录。

在独立开发机上运行 `python3 scripts/check-cache.py ./target/release/spirelens --paths-only --threads 3 --rooms 100` 可测试三组不同起点的四人查询。脚本使用临时回环进程，关闭缓存，每房最多返回 20 项。依次测试前 10 层、第三幕和三次问号宝箱的稀有条件。对照时同时检查实际扫描数、命中数和中途分片数。运行时间包含客户端解析和回环开销。
