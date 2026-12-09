#![forbid(unsafe_code)]

use billing_api::{Invoice, IssueInvoice};

pub struct Billing;

impl IssueInvoice for Billing {
    fn issue(&self, cents: u64) -> Invoice {
        Invoice { cents }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_invoice() {
        assert_eq!(Billing.issue(500).cents, 500);
    }

    #[test]
    fn preserves_zero_value() {
        assert_eq!(Billing.issue(0).cents, 0);
    }
}
