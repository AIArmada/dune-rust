#![forbid(unsafe_code)]

#[derive(Debug, PartialEq, Eq)]
pub struct Invoice {
    pub cents: u64,
}

pub trait IssueInvoice {
    fn issue(&self, cents: u64) -> Invoice;
}
