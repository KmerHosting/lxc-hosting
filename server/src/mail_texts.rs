//! The languages customer emails are written in. The outbox stores the English subject and the
//! facts of each email; the text is chosen when the email is sent, from the language saved on the
//! customer's account. English (in `mail.rs`) is the text of every other language.
//!
//! To add a language: a [`Lang`] value, its code in `from_code`, its `Words`, labels, reasons and
//! templates. The tests check that nothing is missing.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    ZhHans,
    ZhHant,
}

/// The fixed text around the message.
pub struct Words {
    pub html_lang: &'static str,
    /// `chrono` pattern of a UTC time; " UTC" follows it.
    pub date: &'static str,
    pub hello: &'static str,
    pub customer: &'static str,
    pub your_server: &'static str,
    pub open_portal: &'static str,
    /// Before and after the support address.
    pub help_before: &'static str,
    pub help_after: &'static str,
    pub team: &'static str,
    /// The links under the card.
    pub dashboard: &'static str,
    pub help_center: &'static str,
    pub status: &'static str,
    /// Why the customer gets this email.
    pub footer: &'static str,
}

/// One email; `{hostname}` is the server name.
#[derive(Clone, Copy)]
pub struct Text {
    pub subject: &'static str,
    pub title: &'static str,
    pub message: &'static str,
}

const EN: Words = Words {
    html_lang: "en",
    date: "%b %-d, %Y, %-I:%M %p",
    hello: "Hello {name},",
    customer: "customer",
    your_server: "your server",
    open_portal: "Open customer portal",
    help_before: "Need help? Write to ",
    help_after: ".",
    team: "The KmerHosting team",
    dashboard: "Dashboard",
    help_center: "Help center",
    status: "Service status",
    footer: "You are receiving this email because you have a KmerHosting account.",
};
const ZH_HANS: Words = Words {
    html_lang: "zh-Hans",
    date: "%Y年%-m月%-d日 %H:%M",
    hello: "{name}，您好：",
    customer: "尊敬的客户",
    your_server: "您的服务器",
    open_portal: "打开客户控制台",
    help_before: "需要帮助？请发送邮件至 ",
    help_after: "。",
    team: "KmerHosting 团队",
    dashboard: "控制台",
    help_center: "帮助中心",
    status: "服务状态",
    footer: "您收到此邮件，是因为您拥有 KmerHosting 账户。",
};
const ZH_HANT: Words = Words {
    html_lang: "zh-Hant",
    date: "%Y年%-m月%-d日 %H:%M",
    hello: "{name}，您好：",
    customer: "親愛的客戶",
    your_server: "您的伺服器",
    open_portal: "開啟客戶控制台",
    help_before: "需要協助？請寄信至 ",
    help_after: "。",
    team: "KmerHosting 團隊",
    dashboard: "控制台",
    help_center: "說明中心",
    status: "服務狀態",
    footer: "您收到此郵件，是因為您擁有 KmerHosting 帳戶。",
};

/// English label of the details table, Simplified, Traditional.
const LABELS: [[&str; 3]; 13] = [
    ["Server", "服务器", "伺服器"],
    ["Plan", "套餐", "方案"],
    ["Amount", "金额", "金額"],
    ["Account credit", "账户余额", "帳戶餘額"],
    ["Renewal date", "续费日期", "續費日期"],
    ["Stopped on", "停止时间", "停止時間"],
    ["Next attempt", "下次尝试", "下次嘗試"],
    ["Grace period ends", "宽限期结束", "寬限期結束"],
    ["Cancellation date", "退订日期", "取消日期"],
    ["Deletion date", "删除日期", "刪除日期"],
    ["Previous plan", "原套餐", "原方案"],
    ["New plan", "新套餐", "新方案"],
    ["Reason", "原因", "原因"],
];

/// The reasons the Free VPS worker writes or wrote itself. A reason typed by a person stays as it is.
const REASONS: [[&str; 3]; 6] = [
    [
        "The chosen server location is full for the Free VPS. Send a new request and choose another location.",
        "所选服务器节点的 Free VPS 名额已满。请重新提交申请并选择其他节点。",
        "所選伺服器節點的 Free VPS 名額已滿。請重新提交申請並選擇其他節點。",
    ],
    [
        "You already have a Free VPS. One per account at a time.",
        "您已拥有 Free VPS。每个账户同一时间只能拥有一台。",
        "您已擁有 Free VPS。每個帳戶同一時間只能擁有一台。",
    ],
    ["The Free VPS is out of stock right now. Try again later.", "Free VPS 目前名额已满，请稍后再试。", "Free VPS 目前名額已滿，請稍後再試。"],
    [
        "The chosen server location is no longer available. Send a new request and choose another location.",
        "所选服务器节点已不可用。请重新提交申请并选择其他节点。",
        "所選伺服器節點已無法使用。請重新提交申請並選擇其他節點。",
    ],
    ["The Free VPS is not available right now.", "Free VPS 目前不可用。", "Free VPS 目前無法使用。"],
    [
        "Your Free VPS could not be created. Send a new request or contact support.",
        "无法创建您的 Free VPS。请重新提交申请或联系客服。",
        "無法建立您的 Free VPS。請重新提交申請或聯絡客服。",
    ],
];

/// Template, Simplified, Traditional.
const TEMPLATES: [(&str, Text, Text); 15] = [
    (
        "renewal-reminder",
        Text {
            subject: "即将续费 - {hostname}", title: "服务器即将续费", message: "{hostname} 将使用您的账户余额自动续费。请保持余额充足，以免服务中断。"
        },
        Text {
            subject: "即將續費 - {hostname}", title: "伺服器即將續費", message: "{hostname} 將使用您的帳戶餘額自動續費。請保持餘額充足，以免服務中斷。"
        },
    ),
    (
        "renewal-success",
        Text { subject: "服务器已续费 - {hostname}", title: "服务器已续费", message: "{hostname} 已成功续费，并继续正常运行。" },
        Text { subject: "伺服器已續費 - {hostname}", title: "伺服器已續費", message: "{hostname} 已成功續費，並繼續正常運作。" },
    ),
    (
        "renewal-failed",
        Text {
            subject: "续费失败 - {hostname}",
            title: "续费付款失败",
            message: "账户余额不足，无法为 {hostname} 续费。请在宽限期结束前充值，以保持服务器在线。",
        },
        Text {
            subject: "續費失敗 - {hostname}",
            title: "續費付款失敗",
            message: "帳戶餘額不足，無法為 {hostname} 續費。請在寬限期結束前儲值，以保持伺服器在線上。",
        },
    ),
    (
        "suspended",
        Text {
            subject: "服务器已暂停 - {hostname}",
            title: "服务器已暂停",
            message: "由于续费未支付，{hostname} 已停止运行。请在删除日期之前充值，服务器将自动恢复。",
        },
        Text {
            subject: "伺服器已暫停 - {hostname}",
            title: "伺服器已暫停",
            message: "由於續費未付款，{hostname} 已停止運作。請在刪除日期之前儲值，伺服器將自動恢復。",
        },
    ),
    (
        "deletion-warning",
        Text {
            subject: "删除警告 - {hostname}", title: "服务器删除警告", message: "{hostname} 已被安排永久删除。删除后，其数据和 snapshot 将无法恢复。"
        },
        Text {
            subject: "刪除警告 - {hostname}", title: "伺服器刪除警告", message: "{hostname} 已排定永久刪除。刪除後，其資料和 snapshot 將無法復原。"
        },
    ),
    (
        "cancellation-scheduled",
        Text {
            subject: "已预约退订 - {hostname}", title: "已预约退订", message: "{hostname} 在已付费周期结束前仍可使用，之后不会自动续费。"
        },
        Text {
            subject: "已預約取消 - {hostname}", title: "已預約取消", message: "{hostname} 在已付費週期結束前仍可使用，之後不會自動續費。"
        },
    ),
    (
        "cancellation-removed",
        Text { subject: "已恢复自动续费 - {hostname}", title: "已撤销退订", message: "{hostname} 的自动续费已恢复。" },
        Text { subject: "已恢復自動續費 - {hostname}", title: "已撤銷取消", message: "{hostname} 的自動續費已恢復。" },
    ),
    (
        "free-unused",
        Text {
            subject: "您的 Free VPS 将在 2 天后停止 - {hostname}",
            title: "您的 Free VPS 即将停止",
            message: "只要您在使用，{hostname} 就永久免费，但它已至少 5 天未使用。如需保持运行，请在控制台中打开它的页面，或通过 SSH 登录。否则，它将在下方日期停止。数据会保留，您可以随时免费重新启动。",
        },
        Text {
            subject: "您的 Free VPS 將在 2 天後停止 - {hostname}",
            title: "您的 Free VPS 即將停止",
            message: "只要您在使用，{hostname} 就永久免費，但它已至少 5 天未使用。如需保持運作，請在控制台中開啟它的頁面，或透過 SSH 登入。否則，它將在下方日期停止。資料會保留，您可以隨時免費重新啟動。",
        },
    ),
    (
        "free-inactive",
        Text {
            subject: "Free VPS 已停止 - {hostname}",
            title: "您的 Free VPS 已停止",
            message: "{hostname} 已至少 7 天未使用，因此已停止。数据会保留，您可以随时在控制台中打开它的页面，一键免费重新启动。如果再有 30 天未使用，它将连同数据一起删除。之后您可以申请新的 Free VPS。",
        },
        Text {
            subject: "Free VPS 已停止 - {hostname}",
            title: "您的 Free VPS 已停止",
            message: "{hostname} 已至少 7 天未使用，因此已停止。資料會保留，您可以隨時在控制台中開啟它的頁面，一鍵免費重新啟動。如果再有 30 天未使用，它將連同資料一起刪除。之後您可以申請新的 Free VPS。",
        },
    ),
    (
        "cancelled",
        Text {
            subject: "服务器已退订 - {hostname}", title: "服务器已退订", message: "{hostname} 的已付费周期已结束，服务器已停止运行。"
        },
        Text {
            subject: "伺服器已取消 - {hostname}", title: "伺服器已取消", message: "{hostname} 的已付費週期已結束，伺服器已停止運作。"
        },
    ),
    (
        "upgrade-completed",
        Text {
            subject: "服务器已升级 - {hostname}", title: "服务器升级完成", message: "{hostname} 已成功升级。新的月度价格将从下次续费起生效。"
        },
        Text {
            subject: "伺服器已升級 - {hostname}", title: "伺服器升級完成", message: "{hostname} 已成功升級。新的每月價格將從下次續費起生效。"
        },
    ),
    (
        "upgrade-refunded",
        Text {
            subject: "升级已退款 - {hostname}", title: "服务器升级已退款", message: "无法完成 {hostname} 的升级。按比例收取的费用已退回您的账户余额。"
        },
        Text {
            subject: "升級已退款 - {hostname}", title: "伺服器升級已退款", message: "無法完成 {hostname} 的升級。依比例收取的費用已退回您的帳戶餘額。"
        },
    ),
    (
        "free-vps-received",
        Text {
            subject: "已收到您的 Free VPS 申请",
            title: "已收到您的 Free VPS 申请",
            message: "我们已收到您的 Free VPS 申请，正在准备您的服务器，通常需要 1 到 24 小时。开始创建时，您会收到邮件通知。",
        },
        Text {
            subject: "已收到您的 Free VPS 申請",
            title: "已收到您的 Free VPS 申請",
            message: "我們已收到您的 Free VPS 申請，正在準備您的伺服器，通常需要 1 到 24 小時。開始建立時，您會收到電子郵件通知。",
        },
    ),
    (
        "free-vps-approved",
        Text {
            subject: "您的 Free VPS 已获批准",
            title: "您的 Free VPS 已获批准",
            message: "您的申请已获批准。{hostname} 正在创建，几分钟内就会显示在您的控制台中。",
        },
        Text {
            subject: "您的 Free VPS 已核准",
            title: "您的 Free VPS 已核准",
            message: "您的申請已核准。{hostname} 正在建立，幾分鐘內就會顯示在您的控制台中。",
        },
    ),
    (
        "free-vps-rejected",
        Text {
            subject: "您的 Free VPS 申请未通过",
            title: "Free VPS 申请未通过",
            message: "您的 Free VPS 申请未通过，原因见下方。您可以在控制台中重新提交申请。",
        },
        Text {
            subject: "您的 Free VPS 申請未通過",
            title: "Free VPS 申請未通過",
            message: "您的 Free VPS 申請未通過，原因請見下方。您可以在控制台中重新提交申請。",
        },
    ),
];

impl Lang {
    /// The language of an account; English for none, an unknown one, or one without emails yet.
    pub fn from_code(code: Option<&str>) -> Lang {
        match code.map(str::trim) {
            // "zh" is a former value of the account setting.
            Some("zh-Hans" | "zh") => Lang::ZhHans,
            Some("zh-Hant") => Lang::ZhHant,
            _ => Lang::En,
        }
    }

    pub fn words(self) -> &'static Words {
        match self {
            Lang::En => &EN,
            Lang::ZhHans => &ZH_HANS,
            Lang::ZhHant => &ZH_HANT,
        }
    }

    /// The email of a template, None in English and for a template without a translation.
    pub fn template(self, template: &str) -> Option<Text> {
        let (_, hans, hant) = TEMPLATES.iter().find(|(name, ..)| *name == template)?;
        match self {
            Lang::En => None,
            Lang::ZhHans => Some(*hans),
            Lang::ZhHant => Some(*hant),
        }
    }

    fn column(self, rows: &[[&'static str; 3]], english: &str) -> Option<&'static str> {
        rows.iter().find(|row| row[0] == english).map(|row| row[self as usize])
    }

    pub fn label(self, english: &'static str) -> &'static str {
        self.column(&LABELS, english).unwrap_or(english)
    }

    pub fn reason(self, reason: &str) -> String {
        self.column(&REASONS, reason).unwrap_or(reason).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mail::{email_subject, render_email, render_text};
    use serde_json::{Map, Value, json};

    /// Every template the server queues, with the "no translation" test email last.
    const QUEUED: [&str; 15] = [
        "renewal-reminder",
        "renewal-success",
        "renewal-failed",
        "suspended",
        "deletion-warning",
        "cancellation-scheduled",
        "cancellation-removed",
        "free-unused",
        "free-inactive",
        "cancelled",
        "upgrade-completed",
        "upgrade-refunded",
        "free-vps-received",
        "free-vps-approved",
        "free-vps-rejected",
    ];

    fn facts() -> Map<String, Value> {
        json!({
            "customerName": "Li <Wei>", "hostname": "web-1", "planName": "Tiny 2G", "amount": 4.5, "balance": 12,
            "renewsAt": "2027-01-22T13:05:00.000Z", "inactiveAt": "2027-01-23T00:00:00.000Z", "nextAttempt": "2027-01-24T00:00:00.000Z",
            "graceEndsAt": "2027-01-25T00:00:00.000Z", "cancelAt": "2027-01-26T00:00:00.000Z", "deleteAt": "2027-02-21T00:00:00.000Z",
            "fromPlan": "tiny", "toPlan": "Small", "reason": "typed by <hand>"
        })
        .as_object()
        .unwrap()
        .clone()
    }

    fn has_chinese(text: &str) -> bool {
        text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    }

    #[test]
    fn account_languages() {
        for (code, lang) in [("zh-Hans", Lang::ZhHans), ("zh", Lang::ZhHans), ("zh-Hant", Lang::ZhHant), ("fr", Lang::En), ("", Lang::En), ("ZZ", Lang::En)] {
            assert_eq!(Lang::from_code(Some(code)), lang, "{code}");
        }
        assert_eq!(Lang::from_code(None), Lang::En);
        assert_eq!(Lang::default(), Lang::En);
    }

    #[test]
    fn every_queued_email_exists_in_the_three_versions() {
        // The templates named in the code that queues emails are all in the list above.
        let sources = [include_str!("subscriptions.rs"), include_str!("free_vps.rs"), include_str!("free_usage.rs"), include_str!("routes/manage.rs")];
        for source in sources {
            for part in source.split("template: \"").skip(1) {
                let name = part.split('"').next().unwrap();
                assert!(QUEUED.contains(&name), "{name}");
            }
        }
        for template in QUEUED {
            let english = render_email(template, &facts(), Lang::En);
            assert!(!english.contains("Email delivery test") && !has_chinese(&english), "{template}");
            for lang in [Lang::ZhHans, Lang::ZhHant] {
                let html = render_email(template, &facts(), lang);
                assert!(html.contains(&format!("<html lang=\"{}\">", lang.words().html_lang)), "{template}");
                let subject = email_subject(template, "English", &facts(), lang);
                assert!(has_chinese(&subject), "{template}: {subject}");
                for text in [&html, &subject] {
                    assert!(!text.contains('{') && !text.contains('}'), "{template}: {text}");
                }
                // The same facts, and no English label or sentence left.
                for fact in [
                    "Li &lt;Wei&gt;",
                    "Tiny 2G",
                    "$4.50 USD",
                    "$12.00 USD",
                    "2027年1月22日 13:05 UTC",
                    "2027年2月21日 00:00 UTC",
                    "Small",
                    "typed by &lt;hand&gt;",
                ] {
                    assert!(html.contains(fact), "{template}: {fact}");
                }
                for left in [
                    "Hello",
                    "Need help",
                    "customer portal",
                    "The KmerHosting team",
                    "Help center",
                    "You are receiving",
                    "Renewal",
                    "date",
                    "Reason<",
                    "credit",
                ] {
                    assert!(!html.contains(left), "{template}: {left}");
                }
                assert_eq!(html.matches("web-1").count(), english.matches("web-1").count(), "{template}");
            }
        }
    }

    #[test]
    fn the_numbers_of_the_messages_are_the_english_ones() {
        let digits = |text: &str| {
            let mut found: Vec<String> = text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(str::to_string).collect();
            found.sort();
            found
        };
        // The text version has no style, so its only digits are those of the message.
        for template in QUEUED {
            let english = digits(&render_text(template, &Map::new(), Lang::En));
            for lang in [Lang::ZhHans, Lang::ZhHant] {
                assert_eq!(digits(&render_text(template, &Map::new(), lang)), english, "{template}");
            }
        }
    }

    #[test]
    fn missing_facts_and_unknown_templates() {
        let html = render_email("renewal-success", &Map::new(), Lang::ZhHant);
        assert!(html.contains("親愛的客戶，您好：") && html.contains("您的伺服器 已成功續費"));
        // No translation: the whole email is the English one, with its stored subject.
        for lang in [Lang::ZhHans, Lang::ZhHant] {
            assert_eq!(render_email("something-new", &facts(), lang), render_email("something-new", &facts(), Lang::En));
            assert_eq!(email_subject("something-new", "Stored subject", &facts(), lang), "Stored subject");
        }
        assert_eq!(email_subject("renewal-success", "Server renewed - web-1", &facts(), Lang::En), "Server renewed - web-1");
    }

    #[test]
    fn traditional_texts_hold_no_simplified_characters() {
        let simplified = "务为这请个们开关选择删页级备应户账单额续费录验证码购买价队载传机运进时间动从后会电邮见获创显钟";
        let mut all: Vec<&str> = LABELS.iter().chain(REASONS.iter()).map(|row| row[2]).collect();
        all.extend(TEMPLATES.iter().flat_map(|(_, _, hant)| [hant.subject, hant.title, hant.message]));
        let w = Lang::ZhHant.words();
        all.extend([w.hello, w.customer, w.your_server, w.open_portal, w.help_before, w.team, w.dashboard, w.help_center, w.status, w.footer]);
        for text in all {
            assert!(!text.chars().any(|c| simplified.contains(c)), "{text}");
        }
    }
}
