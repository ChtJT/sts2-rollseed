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

[完整参数与示例](query.md)适用于桌面和服务两种模式。服务端统一调度线程，请将 `workers` 设为 0 或省略。浏览器用 `GET /api/catalog` 返回的 `service` 读取实际限制。超出单次预算或结果上限时返回 HTTP 400，超过并发上限时返回 HTTP 429。可稍后使用原查询与最近的断点重试。每次请求都是独立计算，重试时要保留队伍、版本、进度、领取与条件。

| 服务参数 | 默认 | 作用 |
| --- | --- | --- |
| `--threads` | 系统可用 CPU 数减 1，最少 1，最多 16 | 所有房间共享的计算线程总数，可手动指定 1 到 min(可用 CPU 数, 32) |
| `--capacity` | 96 | 同时接收的批量搜索数，范围 1–128 |
| `--max-budget` | 50000000 | 单次请求的扫描颗数上限，最大 100000000 |
| `--max-results` | 20 | 每个请求最多返回多少条，最大 200 |
| `--slice-cpu-ms` | 5000 | 每次请求的计算线程时间预算，1–10000 毫秒 |
| `--slice-wall-ms` | 20000 | 每次请求的实际时间预算，1–30000 毫秒 |
| `--default-version` | 0.115.0 | 网页初始规则。仅影响未指定版本的目录请求，不改变旧版查询 JSON 的语义 |
| `--origin` | 未设置 | 反向代理的完整 HTTPS 来源，包含非默认端口，不带路径或末尾斜杠 |
| `--bind` | 127.0.0.1 | 可显式指定单个私网 IPv4 地址或 100.64.0.0/10 地址，必须同时设置来源和回源密钥 |
| `--proxy-secret-file` | 未设置 | 回源密钥文件，须指定 HTTPS 来源。服务启动时读取一次 |

客户端省略 `limit`、`budget` 时默认请求 10 条和 10 万颗。若管理员下调上限，客户端应显式填写不超过上限的值。服务使用固定大小的计算线程池。每个搜索同一时刻最多提交一小批计算，繁忙时各房间轮流计算，空闲时同一房间可使用多个线程。读取缓慢的客户端等待网络写入时不会占住计算线程。关闭连接后会停止继续调度。

## 分段、断点和网络

服务按小批计算检查用时。一次请求先达到目标、颗数上限、计算时间或实际时间中的任意一项就返回尾帧。线程时间由 [cpu-time](https://docs.rs/cpu-time/latest/cpu_time/struct.ThreadTime.html) 分别读取后累加，系统不能提供线程计时的情况下取对应计算小批的实际用时。排队只占用实际时间。检查点位于小批之间，可能有一个小批及调度等待的误差。代理写入阻塞或网络延迟也可能让客户端更晚收到尾帧。

网页默认使用精简列表、按需加载详情，每轮自动续搜最多 10 分钟。每段之间随机等待 260–539 毫秒。遇到断线、429 或 502–504 时按指数退避并随机错峰，尊重 `Retry-After`，连续重试最多 4 次。自动续搜超时或点击停止会中止当前 HTTP 请求和等待。服务器未启用 GPU 队列。详见[续搜和耗时粗估](query.md#读取在线搜索进度)。

有可用的 gzip 时，服务器对搜索流使用一个 gzip 数据流，每条进度记录都调用 [flush](https://docs.rs/flate2/latest/flate2/write/struct.GzEncoder.html) 立即送出。首帧包含起点，普通查询的进度间隔约 120 毫秒，精简查询运行半秒后无新结果时约 500 毫秒，繁忙时另计排队。返回 `Vary: Accept-Encoding` 与 `X-Accel-Buffering: no`。支持 `br, gzip` 协商 gzip，单独的 br、空值或 `gzip;q=0` 返回原文。CDN 可能重写协商头，参见 [Cloudflare 的 Accept-Encoding 说明](https://developers.cloudflare.com/fundamentals/reference/http-headers/#accept-encoding)。

## 通过 HTTPS 提供网页

同一台主机上的反向代理可以转发整个站点。以下示例中的域名需换成自己的域名。

```sh
./spirelens serve --origin https://seeds.example.com --port 52784 \
  --threads 7 --capacity 96 --max-budget 50000000 --max-results 20
```

使用非特权账户运行。按[示例 Nginx 配置](../deploy/nginx.conf.example)设置真实域名、证书和私钥路径，在 Nginx 的 `http` 块中引入，先做配置检查。只对外提供 HTTPS 入口。反向代理需保留原始 Host，关闭响应缓冲以便及时返回搜索进度，并在客户端断开时停止上游请求。参见 [Nginx 反向代理文档](https://nginx.org/en/docs/http/ngx_http_proxy_module.html)及 [HTTPS 配置](https://nginx.org/en/docs/http/configuring_https_servers.html)。

示例按直接访问网站的浏览器设置了每 IP 最多 4 个同时搜索和请求频率限制。公司网络、校园网、CDN 或自有服务转发可能让多名用户共用同一来源。此时宜在能识别用户的入口按账号或房间限流，并相应调整示例配置。参见 [Nginx 请求频率限制](https://nginx.org/en/docs/http/ngx_http_limit_req_module.html)和[连接数限制](https://nginx.org/en/docs/http/ngx_http_limit_conn_module.html)。

服务检查 Host、存在时的 Origin 和 POST 请求头。任何直接客户端都能填写这些头。需要限制访问者时应在入口配置身份认证。计算服务没有账号、计费、持久队列或跨实例进度存储。原始历史文件、角色身份和路线不会上传，站点会收到查询所需的设置与种子。建议避免记录请求正文。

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
