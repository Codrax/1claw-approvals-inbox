// Loading the queue and the history, shared by the app and the CLI.

use crate::api::Client;
use crate::filter;
use crate::inbox::Item;

/// The consensus queue is optional: plans or keys without it answer 403/404,
/// which shouldn't take the whole inbox down.
fn optional(e: &str) -> bool {
    e.starts_with("403") || e.starts_with("404") || e.starts_with("501")
}

/// Every pending request, newest first.
pub fn pending(c: &mut Client) -> Result<Vec<Item>, String> {
    let mut items: Vec<Item> = c.approvals(Some("pending"), 100)?.iter().map(Item::from_approval).collect();
    match c.pending_approvals(Some("pending"), 100) {
        Ok(p) => items.extend(p.iter().map(Item::from_consensus)),
        Err(e) if optional(&e) => {}
        Err(e) => return Err(e),
    }
    items.retain(|i| i.status.is_pending());
    filter::sort_newest(&mut items);
    Ok(items)
}

/// Decided, expired and cancelled requests, latest decision first.
pub fn history(c: &mut Client, limit: usize) -> Result<Vec<Item>, String> {
    let mut items: Vec<Item> = c.approvals(None, limit)?.iter().map(Item::from_approval).collect();
    if let Ok(p) = c.pending_approvals(None, limit) {
        items.extend(p.iter().map(Item::from_consensus));
    }
    items.retain(|i| !i.status.is_pending());
    filter::sort_decided(&mut items);
    Ok(items)
}
