//! Free addresses of before own domains (domains.rs), still served for the projects that have one.
//! nginx on the host: `<slug>.<zone>` → the project's container. The host's wildcard certificate
//! for the zone is used when there is one (host77: /etc/letsencrypt/live/host77-wildcard); else a
//! certificate is requested per name through domain_proxy (HTTP-01), as for VPS free domains.

use crate::domain_proxy::{ProxyInput, provision_domain_proxy, remove_domain_proxy, render_tls_domain_config};
use crate::error::{Error, Result};
use crate::hosts::Host;

fn file_name(slug: &str) -> String {
    format!("kh-instant-{slug}.conf")
}

/// Directory name of a certificate whose SAN covers `*.<zone>`, if the host has one.
pub async fn wildcard_cert(host: &Host, zone: &str) -> Option<String> {
    let wanted = format!("DNS:*.{zone}");
    let mut names = host.list_dir("/etc/letsencrypt/live").await;
    names.sort_by_key(|n| !n.contains("wildcard"));
    for name in names.into_iter().filter(|n| n != "README" && n.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'.')) {
        let args = crate::args!["x509", "-in", format!("/etc/letsencrypt/live/{name}/fullchain.pem"), "-noout", "-ext", "subjectAltName"];
        if let Ok(out) = host.exec("/usr/bin/openssl", &args, 10_000).await
            && out.stdout.split([',', '\n']).any(|s| s.trim().eq_ignore_ascii_case(&wanted))
        {
            return Some(name);
        }
    }
    None
}

/// The page shown while a project is suspended.
pub fn render_suspended(domain: &str, cert: &str) -> String {
    format!(
        "server {{\n  listen 80;\n  listen [::]:80;\n  server_name {domain};\n  return 301 https://$host$request_uri;\n}}\n\nserver {{\n  listen 443 ssl;\n  listen [::]:443 ssl;\n  server_name {domain};\n  ssl_certificate /etc/letsencrypt/live/{cert}/fullchain.pem;\n  ssl_certificate_key /etc/letsencrypt/live/{cert}/privkey.pem;\n  ssl_protocols TLSv1.2 TLSv1.3;\n  default_type text/plain;\n  return 503 \"This project is suspended.\\n\";\n}}\n"
    )
}

async fn reload(host: &Host) -> Result<()> {
    host.exec("/usr/sbin/nginx", &crate::args!["-t"], 30_000).await.map_err(|e| Error::msg(format!("nginx -t failed: {}", e.stderr.trim())))?;
    host.exec("/usr/bin/systemctl", &crate::args!["reload", "nginx"], 30_000).await?;
    Ok(())
}

/// Writes (or rewrites) the route of a project. Returns the certificate name used.
pub async fn publish(host: &Host, slug: &str, domain: &str, ipv4: &str, port: u16, suspended: bool) -> Result<String> {
    let zone = host.free_zone();
    let Some(cert) = wildcard_cert(host, &zone).await else {
        // No wildcard on this host: per-name certificate through the VPS domain proxy.
        if suspended {
            remove_domain_proxy(host, &format!("instant-{slug}"), None).await?;
            return Ok(String::new());
        }
        return provision_domain_proxy(ProxyInput {
            host,
            id: &format!("instant-{slug}"),
            domain,
            private_ipv4: ipv4,
            public_host: host.public_ipv4.as_deref().unwrap_or(""),
            target_port: port as i64,
            aliases: false,
        })
        .await;
    };
    let (available, enabled) = host.nginx_dirs();
    let name = file_name(slug);
    let content = if suspended { render_suspended(domain, &cert) } else { render_tls_domain_config(domain, ipv4, port as i64, &cert, &[]) };
    let path = format!("{available}/{name}");
    let previous = host.read_file(&path).await.ok().flatten();
    host.write_file(&path, content.as_bytes(), 0o644).await?;
    host.symlink(&path, &format!("{enabled}/{name}")).await?;
    if let Err(e) = reload(host).await {
        match previous {
            Some(old) => {
                let _ = host.write_file(&path, old.as_bytes(), 0o644).await;
            }
            None => {
                let _ = host.remove_file(&format!("{enabled}/{name}")).await;
                let _ = host.remove_file(&path).await;
            }
        }
        let _ = reload(host).await;
        return Err(e);
    }
    Ok(cert)
}

pub async fn unpublish(host: &Host, slug: &str) -> Result<()> {
    let (available, enabled) = host.nginx_dirs();
    let name = file_name(slug);
    let had = host.path_exists(&format!("{available}/{name}")).await;
    host.remove_file(&format!("{enabled}/{name}")).await?;
    host.remove_file(&format!("{available}/{name}")).await?;
    if had {
        reload(host).await?;
    } else {
        let _ = remove_domain_proxy(host, &format!("instant-{slug}"), None).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn suspended_page_has_no_upstream() {
        let s = super::render_suspended("abcd.host77.kmerhosting.com", "host77-wildcard");
        assert!(s.contains("return 503"));
        assert!(!s.contains("proxy_pass"));
        assert!(s.contains("/etc/letsencrypt/live/host77-wildcard/fullchain.pem"));
    }
}
