//! Use separate processes because a metrics recorder is global and installed once.
use reqwest::{Client, StatusCode};
use std::{
    net::TcpListener,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Gateway {
    child: Child,
    _dir: tempfile::TempDir,
    admin: String,
    proxy: String,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Gateway {
    async fn start(client: &Client, digest: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let [admin, proxy] = ports.each_ref().map(|l| l.local_addr().unwrap());
        std::fs::write(dir.path().join("config.toml"), format!(
            "[server]\nadmin_addr='{admin}'\nproxy_addr='{proxy}'\n[database]\npath='test.db'\n[observability.logging]\ndir=''\n"
        )).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                dir.path().join("config.toml"),
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tokreef"));
        cmd.args(["--config", "config.toml"])
            .current_dir(dir.path())
            .env_clear()
            .env("TOKREEF_KEY_DIR", dir.path().join("keys"))
            .stdout(Stdio::null());
        if let Some(value) = digest {
            cmd.env("TOKREEF_METRICS_TOKEN_SHA256", value);
        }
        drop(ports);
        let mut gateway = Self {
            child: cmd.spawn().unwrap(),
            _dir: dir,
            admin: format!("http://{admin}"),
            proxy: format!("http://{proxy}"),
        };
        for _ in 0..150 {
            assert!(gateway.child.try_wait().unwrap().is_none());
            if client
                .get(format!("{}/health", gateway.admin))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                return gateway;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("gateway failed to become ready")
    }
}

#[tokio::test]
async fn monitoring_gate_and_actual_proxy_metrics() {
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();
    let token = "synthetic-metrics-secret";
    for value in [None, Some(""), Some("invalid")] {
        let gw = Gateway::start(&client, value).await;
        let response = client
            .get(format!("{}/metrics", gw.admin))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
    let digest = tokreef::auth::service::hash_sk(token);
    let gw = Gateway::start(&client, Some(&digest)).await;
    let url = format!("{}/metrics", gw.admin);
    for request in [client.get(&url), client.get(&url).bearer_auth("wrong")] {
        assert_eq!(request.send().await.unwrap().status(), StatusCode::NOT_FOUND);
    }
    let proxy = format!("{}/v1/chat/completions", gw.proxy);
    for _ in 0..10 {
        assert_eq!(
            client
                .post(&proxy)
                .json(&serde_json::json!({}))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let mut requests = tokio::task::JoinSet::new();
    for _ in 0..24 {
        let req = client.get(&url).bearer_auth(token);
        requests.spawn(async move { req.send().await.unwrap() });
    }
    let mut ok = 0;
    while let Some(r) = requests.join_next().await {
        let response = r.unwrap();
        if response.status() == StatusCode::SERVICE_UNAVAILABLE {
            assert_eq!(response.headers()["retry-after"], "1");
            continue;
        }
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let text = response.text().await.unwrap();
        assert!(text.contains("tokreef_proxy_headers_seconds_count{outcome=\"error\"} 10\n"));
        assert!(text.contains("tokreef_proxy_headers_seconds{outcome=\"error\",quantile=\"0.95\"}"));
        assert!(text.contains("tokreef_metrics_dropped_total 0\n"));
        assert!(!text.contains(token) && !text.contains(&digest));
        ok += 1;
    }
    assert!(ok > 0);
}
