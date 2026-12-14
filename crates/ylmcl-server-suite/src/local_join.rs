//! On explicit local join only. Check this JVM and the selected port
//! without connecting to it. No endpoint table leaves the call.
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
};

pub fn confirm(pid: u32, port: u16) -> Result<(), String> {
    let mut matched = false;
    for family in [AF_INET, AF_INET6] {
        let mut words = vec![0u32; 1024];
        for retry in 0..=2 {
            let mut size = (words.len() * 4) as u32;
            // SAFETY: aligned writable buffer with its size in bytes.
            let code = unsafe {
                GetExtendedTcpTable(
                    words.as_mut_ptr().cast(),
                    &mut size,
                    0,
                    family.into(),
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if code == ERROR_INSUFFICIENT_BUFFER && retry < 2 && size <= 16 * 1024 * 1024 {
                words.resize((size as usize).div_ceil(4), 0);
                continue;
            }
            if code != 0 {
                return Err(format!(
                    "无法确认本机服务端监听状态（{code}），请稍后重试。"
                ));
            }
            break;
        }
        let stride = if family == AF_INET {
            size_of::<MIB_TCPROW_OWNER_PID>()
        } else {
            size_of::<MIB_TCP6ROW_OWNER_PID>()
        } / 4;
        let count = words[0] as usize;
        if count > (words.len() - 1) / stride {
            return Err("本机监听记录不完整".into());
        }
        for row in words[1..].chunks_exact(stride).take(count) {
            // SAFETY: one complete Windows row, only integer/byte fields.
            let (eligible, raw, owner) = unsafe {
                if family == AF_INET {
                    let r = row.as_ptr().cast::<MIB_TCPROW_OWNER_PID>().read_unaligned();
                    (
                        r.dwLocalAddr == 0 || r.dwLocalAddr.to_ne_bytes() == [127, 0, 0, 1],
                        r.dwLocalPort,
                        r.dwOwningPid,
                    )
                } else {
                    let r = row
                        .as_ptr()
                        .cast::<MIB_TCP6ROW_OWNER_PID>()
                        .read_unaligned();
                    (
                        r.ucLocalAddr == [0; 16]
                            || r.ucLocalAddr
                                == std::net::Ipv4Addr::LOCALHOST.to_ipv6_mapped().octets(),
                        r.dwLocalPort,
                        r.dwOwningPid,
                    )
                }
            };
            if eligible && u16::from_be(raw as u16) == port {
                if owner != pid {
                    return Err("本机端口还由其他进程监听，未尝试连接。".into());
                }
                matched = true;
            }
        }
    }
    matched
        .then_some(())
        .ok_or_else(|| "未确认本次服务端进程监听该回环端口，请核对绑定地址和启动参数。".into())
}
#[cfg(test)]
mod tests {
    #[test]
    fn only_the_listener_owner_qualifies() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        super::confirm(std::process::id(), port).unwrap();
        assert!(super::confirm(0, port).is_err());
        drop(listener);
        assert!(super::confirm(std::process::id(), port).is_err());
    }
}
