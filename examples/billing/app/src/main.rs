#![forbid(unsafe_code)]

use billing::Billing;
use billing_api::IssueInvoice;

fn main() {
    let invoice = Billing.issue(500);
    println!("{}", invoice.cents);
}
