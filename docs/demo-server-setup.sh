#!/usr/bin/env bash
# CoreTerm 演示视频 · 演示机一次性初始化（Ubuntu 22.04 / 24.04，Debian 12 亦可）
#
# 用法：把本文件拷到演示机，用你自己的账号跑 `bash demo-server-setup.sh`（脚本内部自己 sudo；
# 不要 `sudo bash`，否则加进 docker 组的是 root，你的 SSH 账号还是进不去容器页）。
# 做完之后：
#   - nginx 在跑，/var/log/nginx/error.log 普通用户可读；后台每秒制造一条 404 记录 → 镜头 5
#   - 3 个 docker 容器：web-demo(8080) / cache-demo(6379) / worker-demo(每 2 秒一行日志) → 镜头 8
#   - ufw 已启用：8080、6379 放行（6379 是敏感端口，会进「高危」），9000 仅网段放行，9001 不放行 → 镜头 9
#
# 注意：这是一台「演示专用」机器的脚本，别在正经服务器上跑。
#   - 6379（redis）被 docker 发布到 0.0.0.0 —— docker 的端口发布是直接插 DNAT 规则、绕过 ufw 的，
#     所以「ufw 放行」只是让面板显示成「高危」，真正兜底的是机器本身不对外。
#     建议在 VMware / VirtualBox 的 NAT 或 Host-only 网卡里做；真用公网云主机，
#     请在云安全组里把 6379 / 8080 限制成只有你自己的 IP 能访问。
#
# 录完收尾：
#   pkill -f 'missing-'                       # 停掉 error.log 生成器
#   pkill -f 'http.server 900'                # 停掉 9000 / 9001 两个监听
#   sudo ufw delete allow 6379/tcp            # 清掉故意放开的高危口
#   sudo docker stop web-demo cache-demo worker-demo

set -euo pipefail

step() { printf '\n==> %s\n' "$1"; }

step '主机名 → web-01（可选，画面里更好认）'
sudo hostnamectl set-hostname web-01 || true

step '安装 nginx / ufw / python3 / docker'
sudo apt-get update -qq
sudo apt-get install -y -qq nginx ufw python3 docker.io curl >/dev/null

step 'nginx 启动；error.log 放开给普通用户读（跟读面板以 SSH 用户身份跑）'
sudo systemctl enable --now nginx
sudo chmod 644 /var/log/nginx/error.log

step '后台每秒往 error.log 写一条（404 → open() failed），录完 pkill -f missing-'
if ! pgrep -f 'missing-' >/dev/null; then
  nohup bash -c 'while true; do curl -s -o /dev/null "http://127.0.0.1/missing-$(date +%s)"; sleep 1; done' >/dev/null 2>&1 &
fi

step 'docker：镜像先拉好，容器按固定名字重建（重复执行不会名字冲突）'
sudo usermod -aG docker "$USER"
sudo docker pull -q nginx:alpine >/dev/null
sudo docker pull -q redis:7-alpine >/dev/null
sudo docker pull -q alpine:3.20 >/dev/null
sudo docker rm -f web-demo cache-demo worker-demo >/dev/null 2>&1 || true
sudo docker run -d --name web-demo -p 8080:80 nginx:alpine >/dev/null
sudo docker run -d --name cache-demo -p 6379:6379 redis:7-alpine >/dev/null
sudo docker run -d --name worker-demo alpine:3.20 \
  sh -c 'while true; do echo "[worker] job done $(date "+%F %T")"; sleep 2; done' >/dev/null

step '两个本地监听口：9000 只对网段放行 / 9001 不放行'
if ! pgrep -f 'http.server 9000' >/dev/null; then
  nohup python3 -m http.server 9000 --bind 0.0.0.0 >/tmp/http9000.log 2>&1 &
fi
if ! pgrep -f 'http.server 9001' >/dev/null; then
  nohup python3 -m http.server 9001 --bind 0.0.0.0 >/tmp/http9001.log 2>&1 &
fi

step 'ufw 规则：22 / 8080 / 6379 放行，9000 仅 192.168.0.0/16，9001 不放行'
sudo ufw allow 22/tcp >/dev/null
sudo ufw allow 8080/tcp >/dev/null
sudo ufw allow 6379/tcp >/dev/null
sudo ufw allow from 192.168.0.0/16 to any port 9000 proto tcp >/dev/null
sudo ufw --force enable >/dev/null

step '完成。当前状态：'
sudo ufw status verbose
echo
sudo docker ps --format 'table {{.Names}}\t{{.Image}}\t{{.Ports}}'
echo
echo '提示：docker 组要重新登录才生效 —— 现在断开 SSH、重新连一次 web-01，再打开「容器」页。'