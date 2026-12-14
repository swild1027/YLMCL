//! On explicit local join only. Check this JVM and the selected port
//! without connecting to it. No endpoint table leaves the call.
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::AF_INET,
};

pub fn confirm(pid: u32, port: u16) -> Result<(), String> {
    // The game receives 127.0.0.1. An IPv6 wildcard row has no
    // IPV6_V6ONLY evidence. Require the IPv4 listener projection.
    let mut matched = false;
    let mut words = vec![0u32; 1024];
    for retry in 0..=2 {
        let mut size = (words.len() * 4) as u32;
        // SAFETY: aligned writable buffer with its size in bytes.
        let code = unsafe {
            GetExtendedTcpTable(
                words.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET.into(),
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
    let stride = size_of::<MIB_TCPROW_OWNER_PID>() / 4;
    let count = words[0] as usize;
    if count > (words.len() - 1) / stride {
        return Err("本机监听记录不完整".into());
    }
    for row in words[1..].chunks_exact(stride).take(count) {
        // SAFETY: one complete Windows row, only integer/byte fields.
        let r = unsafe { row.as_ptr().cast::<MIB_TCPROW_OWNER_PID>().read_unaligned() };
        if (r.dwLocalAddr == 0 || r.dwLocalAddr.to_ne_bytes() == [127, 0, 0, 1])
            && u16::from_be(r.dwLocalPort as u16) == port
        {
            if r.dwOwningPid != pid {
                return Err("本机端口还由其他进程监听，未尝试连接。".into());
            }
            matched = true;
        }
    }
    matched.then_some(()).ok_or_else(|| {
        "未确认本次服务端监听 IPv4 回环端口。请核对绑定地址，或从游戏内手动连接。".into()
    })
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

    #[test]
    fn ipv4_projection_distinguishes_v6_only_dual_and_same_port() {
        use socket2::{Domain, Socket, Type};
        let socket = |only| {
            let s = Socket::new(Domain::IPV6, Type::STREAM, None).unwrap();
            s.set_only_v6(only).unwrap();
            s.bind(&"[::]:0".parse::<std::net::SocketAddr>().unwrap().into())
                .unwrap();
            s.listen(1).unwrap();
            let port = s.local_addr().unwrap().as_socket().unwrap().port();
            (s, port)
        };
        let pid = std::process::id();
        let (_v6, port) = socket(true);
        assert!(super::confirm(pid, port).is_err());
        let _v4 = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        super::confirm(pid, port).unwrap();
        let (_dual, port) = socket(false);
        super::confirm(pid, port).unwrap();
        assert!(super::confirm(0, port).is_err());
    }
}
