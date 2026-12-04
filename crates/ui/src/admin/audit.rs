//! The audit chain's state and its checkpoints.

use super::{Badge, badge, data_table, moment};
use crate::{
    clients::copy,
    layout::{Pager, alert_notice, info, page_head, pager},
};
use sourceorigin_common::admin::{AuditPage, ChainPoint, Pruning, VerificationKeys};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// The command pruning the chain through `position`, a checkpoint's or the
/// placeholder for one, checking against the saved key when the server's own is
/// `uncommitted`, and ending in the reason for whoever runs it to fill in.
fn prune_command(position: &str, uncommitted: bool) -> String {
    let key = if uncommitted {
        " --key audit-key.pub"
    } else {
        ""
    };
    format!(r#"auth-service audit prune --through {position}{key} --reason "<why>""#)
}

/// The audit chain, as stored and as last verified, why the last attempt to
/// verify it was refused, if it was, then the `page` of its checkpoints, newest
/// first, each with a button copying the command that prunes through it, or why
/// the chain may not be, and the pager of `pages`, while there are any. `keys`
/// are those a verification from here checks against.
#[component]
pub async fn audit_page<'a>(
    /// The chain, and the checkpoints shown.
    page: &'a AuditPage,
    /// Where the checkpoints shown stand among them all, and the pages around.
    pages: &'a Pager,
    /// The keys the chain is verified with.
    keys: VerificationKeys,
    #[into]
    #[default]
    /// Why the last attempt to verify was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    let uncommitted = keys == VerificationKeys::Uncommitted;
    Ok(view! {
        page_head(
            title: "Audit history",
            mark: view! {
                info(text: "Every event is hash-chained, and checkpoints of the chain are signed.")
            },
            lead: "For the authoritative check, run auth-service audit verify from a trusted build."
                .to_owned(),
        )
        alert_notice(message: refusal)
        chain_card(page: page, uncommitted: uncommitted)
        <section class="card">
            <header>
                <h2>
                    "Checkpoints"
                </h2>
                info(text: "Pruning deletes every event up to a checkpoint. Its command verifies \
                            the chain again first, and refuses if it breaks at or before that \
                            checkpoint.")
            </header>
            <p class="help">
                "To prune, run "
                <code>(prune_command("<position>", uncommitted))</code>
                " as the database owner, which auth never holds."
            </p>
            data_table(
                headings: &["position", "signed", ""],
                empty: "No checkpoint to show.",
                filled: !page.checkpoints.is_empty(),
                for checkpoint in &page.checkpoints {
                    let position = checkpoint.point.position;
                    let id = format!("prune-{position}");
                    let label = format!("the command pruning through {position}");
                    <tr>
                        <td><code title=(checkpoint.point.hash.as_str())>(position.to_string())</code></td>
                        <td>moment(at: checkpoint.signed_at)</td>
                        <td class="right">
                            match &checkpoint.pruning {
                                Pruning::Prunable => {
                                    <code class="visually-hidden" id=(id.as_str())>(prune_command(&position.to_string(), uncommitted))</code>
                                    copy(target: id.as_str(), label: label.as_str(), icon_only: true)
                                },
                                Pruning::Pruned { .. } => {
                                    badge(shown: Badge::new("neutral", "Pruned"))
                                },
                                Pruning::Broken(broken) => {
                                    <span class="badge danger">(format!("Broken at {}", broken.position))</span>
                                },
                            }
                        </td>
                    </tr>
                }
            )
        </section>
        if !page.checkpoints.is_empty() {
            pager(pages: pages, what: "checkpoints")
        }
    })
}

/// The chain as stored and as the `page`'s newest recorded verification found it,
/// which its badge says and a tip qualifies, with the form that verifies it
/// again in its header, warning of keys a compromised server could hold if they
/// are `uncommitted`.
#[component]
async fn chain_card<'a>(
    /// The checkpoints the card summarizes.
    page: &'a AuditPage,
    /// Whether no audit key is committed for the environment, so checkpoints are
    /// checked against the server's own key.
    uncommitted: bool,
) -> Result<impl View> {
    let chain = &page.chain;
    let point = |point: &Option<ChainPoint>| {
        point
            .as_ref()
            .map_or_else(|| "None".to_owned(), ChainPoint::to_string)
    };
    let position = |point: &Option<ChainPoint>| point.as_ref().map_or(0, |point| point.position);
    let verification = page
        .verified
        .as_ref()
        .map(|verified| &verified.verification);
    let broken = verification.and_then(|verification| verification.broken.as_ref());
    let since = verification
        .filter(|verification| verification.broken.is_none())
        .map(|verification| position(&chain.newest).saturating_sub(position(&verification.newest)));
    let status = match (verification, broken) {
        (None, _) => Badge::new("warning", "Not verified"),
        (Some(_), Some(_)) => Badge::new("danger", "Broken at last check"),
        (Some(_), None) => Badge::new("ok", "Intact at last check"),
    };
    let broken = broken.map(|broken| {
        format!(
            "The last check found the chain broken at position {}: {}. \
             The change may also be a removal or insertion just before it.",
            broken.position, broken.problem
        )
    });
    Ok(view! {
        <section class="card">
            <header>
                <h2>
                    "Chain"
                </h2>
                badge(shown: status)
                info(text: "The newest verification the audit log records, not a check made \
                            now: events sealed since were not checked, and someone with auth's \
                            database role could record a forged result.")
                <form method="post" data-submit-once="">
                    <button
                        class="secondary small tip-end"
                        data-tip="Recomputes the whole history, as auth-service audit verify does, and records what it finds. Auth verifies on its own once no one has for six hours."
                    >
                        "Verify now"
                    </button>
                </form>
            </header>
            <div class="body">
                alert_notice(message: broken.as_deref())
                if uncommitted {
                    <p class="notice warning">
                        "No audit key is committed for this environment, so checkpoints are checked \
                         against this server's own key, which a compromised server could have used. \
                         To prune, first save it with auth-service keys audit > audit-key.pub."
                    </p>
                }
                <dl class="facts">
                    <dt>"Last verified"</dt>
                    <dd>
                        if let Some(verified) = &page.verified {
                            moment(at: verified.at)
                        } else {
                            "Never"
                        }
                    </dd>
                    if let Some(verification) = verification {
                        <dt>"Events checked"</dt><dd>(verification.events_checked.to_string())</dd>
                        <dt>"Checkpoints checked"</dt><dd>(verification.checkpoints_checked.to_string())</dd>
                        <dt>"Keys"</dt><dd>(verification.keys.to_string())</dd>
                    }
                    if let Some(since) = since {
                        <dt>"Sealed since"</dt><dd>(since.to_string())</dd>
                    }
                    <dt>"Unsealed"</dt><dd>(chain.unsealed.to_string())</dd>
                    <dt>"Pruned through"</dt><dd><code>(point(&chain.anchor))</code></dd>
                    <dt>"Newest"</dt><dd><code>(point(&chain.newest))</code></dd>
                </dl>
            </div>
        </section>
    })
}
