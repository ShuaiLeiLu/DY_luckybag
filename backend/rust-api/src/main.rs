use std::env;
use std::io::{self, ErrorKind};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use socket2::SockRef;
use tokio::net::{TcpListener, TcpSocket};
use zhisuan_api::{
    DEFAULT_DATABASE_URL, DEFAULT_PORT, app, connect, initialize_daily_reports, migrate,
    reconcile_schedules, run_schedule_services,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let port = env::var("PORT")
        .ok()
        .filter(|value| !value.is_empty())
        .map_or(Ok(DEFAULT_PORT), |value| value.parse())?;
    let mut args = env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == "healthcheck") && args.next().is_none() {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(2))
            .build()?;
        let response = client
            .get(format!("http://127.0.0.1:{port}/health"))
            .send()
            .await?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(std::io::Error::other("health check did not return HTTP 200").into());
        }
        return Ok(());
    }
    let url = env::var("DATABASE_URL")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_owned());

    let database = connect(&url).await?;
    migrate(&database).await?;
    let started = chrono::Utc::now();
    reconcile_schedules(&database, None, started)
        .await
        .map_err(|error| -> Box<dyn std::error::Error> { error })?;
    initialize_daily_reports(&database, started).await?;
    tokio::spawn(run_schedule_services(database.clone(), started));
    let listener = listen(port)?;
    tracing::info!(address = %listener.local_addr()?, "local Rust API ready");
    axum::serve(listener, app(database)).await?;
    Ok(())
}

fn listen(port: u16) -> io::Result<TcpListener> {
    let ipv6 = TcpSocket::new_v6().and_then(|socket| {
        SockRef::from(&socket).set_only_v6(false)?;
        listen_on(socket, (Ipv6Addr::UNSPECIFIED, port).into())
    });
    match ipv6 {
        Err(error)
            if !matches!(
                error.kind(),
                ErrorKind::AddrInUse | ErrorKind::PermissionDenied
            ) =>
        {
            listen_on(TcpSocket::new_v4()?, (Ipv4Addr::UNSPECIFIED, port).into())
        }
        result => result,
    }
}

fn listen_on(socket: TcpSocket, address: SocketAddr) -> io::Result<TcpListener> {
    #[cfg(not(windows))]
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    // Use the system's listen queue limit.
    socket.listen(i32::MAX as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_conflict_on_ipv6_prevents_binding_only_ipv4() {
        let Ok(socket) = std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) else {
            return;
        };
        let port = socket.local_addr().unwrap().port();
        assert_eq!(listen(port).unwrap_err().kind(), ErrorKind::AddrInUse);
    }
}
