#!/usr/bin/env bash
set -euo pipefail

public_ip=${1:?Set the production IPv4 address}
bridge=br-fingerbox
chain=FINGERBOX-EGRESS

iptables -w -N "$chain" 2>/dev/null || iptables -w -S "$chain" >/dev/null
iptables -w -C "$chain" -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN 2>/dev/null ||
  iptables -w -A "$chain" -m conntrack --ctstate ESTABLISHED,RELATED -j RETURN
iptables -w -C "$chain" -o "$bridge" -j RETURN 2>/dev/null ||
  iptables -w -A "$chain" -o "$bridge" -j RETURN

for subnet in 0.0.0.0/8 10.0.0.0/8 100.64.0.0/10 127.0.0.0/8 169.254.0.0/16 172.16.0.0/12 \
  192.168.0.0/16 198.18.0.0/15 224.0.0.0/4 240.0.0.0/4 "$public_ip/32"; do
  iptables -w -C "$chain" -d "$subnet" -j REJECT 2>/dev/null ||
    iptables -w -A "$chain" -d "$subnet" -j REJECT
done

iptables -w -C DOCKER-USER -i "$bridge" -j "$chain" 2>/dev/null ||
  iptables -w -I DOCKER-USER -i "$bridge" -j "$chain"
iptables -w -C INPUT -i "$bridge" -m conntrack --ctstate NEW -j REJECT 2>/dev/null ||
  iptables -w -I INPUT -i "$bridge" -m conntrack --ctstate NEW -j REJECT
