use chrono::NaiveDate;
use serde_json::{json, Value};
use std::cmp::Ordering as CmpOrdering;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::supplier_login::M_SMI_HOST;
use super::upload_format::take;
use crate::services::local_server::types::SourceInvoice;
use crate::services::update::update_progress;

fn format_date(date: &str) -> String {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%d/%m/%Y").to_string())
        .unwrap_or_else(|_| date.to_string()) // nếu parse lỗi thì trả về chuỗi gốc
}

/// Một trang danh sách hóa đơn (trang đầu là 0). Hết hóa đơn thì trả về rỗng.
pub(super) async fn fetch_m_page(
    host: &str,
    invoice_type: u8,
    from_date: &str,
    to_date: &str,
    token: Option<&str>,
    delay: Option<u64>,
    tax_code: &str,
    page: usize,
) -> Result<Vec<Value>, String> {
    let purchase = matches!(invoice_type, 1 | 3);
    let mut params: HashMap<String, Value> = HashMap::from([
        ("size".to_string(), json!(50)),
        ("page".to_string(), json!(page + 1)),
        (
            "invoiceType".to_string(),
            json!(if purchase {
                "INPUT_ELECTRONIC_INVOICE"
            } else {
                "OUTPUT_ELECTRONIC_INVOICE"
            }),
        ),
        (
            "invoiceReleaseDateFrom".to_string(),
            json!(format_date(from_date)),
        ),
        (
            "invoiceReleaseDateTo".to_string(),
            json!(format_date(to_date)),
        ),
        (
            if purchase { "buyerTaxNo" } else { "sellerTaxNo" }.to_string(),
            json!(tax_code),
        ),
    ]);
    if matches!(invoice_type, 3 | 4) {
        params.insert("khhdon".to_string(), json!("M"));
    }
    let headers = token.map(|t| HashMap::from([("apiToken".to_string(), t.to_string())]));
    let url = format!("{host}/api/qlhd-api/invoices");
    let mut res: Value = crate::api::http::get(&url, None, delay, headers, Some(params)).await?;
    Ok(match take(&mut res, "listInvoice") {
        Value::Array(items) => items,
        _ => Vec::new(),
    })
}

async fn fetch_m_invoices(
    invoice_type: u8,
    from_date: String,
    to_date: String,
    token: Option<String>,
    delay: Option<u64>,
    cancel: Arc<AtomicBool>,
    tax_code: String,
) -> Result<Vec<Value>, String> {
    let mut result = Vec::new();
    let mut page = 0;

    while !cancel.load(Ordering::Relaxed) {
        let items = fetch_m_page(
            M_SMI_HOST,
            invoice_type,
            &from_date,
            &to_date,
            token.as_deref(),
            delay,
            &tax_code,
            page,
        )
        .await?;
        if items.is_empty() {
            break;
        }
        result.extend(items);
        page += 1;
    }

    result.sort_by(|a, b| {
        let date_a = a["tdlap"].as_str().unwrap_or("");
        let date_b = b["tdlap"].as_str().unwrap_or("");

        match date_a.cmp(date_b) {
            CmpOrdering::Equal => {
                let no_a = a["shdon"]
                    .as_str()
                    .unwrap_or("0")
                    .parse::<u64>()
                    .unwrap_or(0);

                let no_b = b["shdon"]
                    .as_str()
                    .unwrap_or("0")
                    .parse::<u64>()
                    .unwrap_or(0);

                no_a.cmp(&no_b)
            }
            other => other,
        }
    });

    Ok(result)
}

pub async fn run_sync_flow_m_invoice(
    tenant_id: String,
    org_unit_id: String,
    invoice_type: u8,
    from_date: String,
    to_date: String,
    token: Option<String>,
    delay: Option<u64>,
    tax_code: String,
) {
    let cancel = crate::state::get_cancel_flag();

    let invoices = match fetch_m_invoices(
        invoice_type,
        from_date,
        to_date,
        token.clone(),
        delay,
        cancel.clone(),
        tax_code,
    )
    .await
    {
        Ok(v) => v,
        Err(e) => {
            println!("ERROR: {}", e);
            update_progress(None);
            crate::state::update_sync_emit(&tenant_id, |s| {
                s.running = false;
                s.current_invoice = None;
                s.is_error_api = true;
            });
            return;
        }
    };
    let num_of_invoice: usize = invoices.len();
    let mut completed: usize = 0;
    let payload = json!({
        "total":Some(num_of_invoice)
    });
    update_progress(Some(&payload));
    crate::state::update_sync_emit(&tenant_id, |s| {
        s.total = Some(num_of_invoice);
    });

    for item in invoices {
        let tdlap = item["tdlap"].as_str().unwrap_or("");
        let khhdon = item["khhdon"].as_str().unwrap_or("");
        let shdon = item["shdon"].as_i64().unwrap_or(0);

        match crate::api::http::post_data(&tenant_id, &org_unit_id, SourceInvoice::M_Smi, &item)
            .await
        {
            Ok(_) => {
                completed += 1;
                let payload = json!({
                    "completed":Some(completed),
                    "invoice":{
                        "invoiceDate": tdlap,
                        "invoiceNumber": shdon,
                        "invoiceSerial": khhdon
                    }
                });
                update_progress(Some(&payload));
                crate::state::update_sync_emit(&tenant_id, |s| {
                    s.completed += 1;
                    s.success += 1;
                    s.current_invoice = Some(item.clone());
                });
            }
            Err(err) => {
                eprintln!("Post invoice failed: {}", err);
                completed += 1;
                let payload = json!({
                    "completed":Some(completed),
                    "invoice":{
                        "invoiceDate": tdlap,
                        "invoiceNumber": shdon,
                        "invoiceSerial": khhdon
                    }
                });
                update_progress(Some(&payload));
                crate::state::update_sync_emit(&tenant_id, |s| {
                    s.completed += 1;
                    s.failed += 1;
                    s.current_invoice = Some(item.clone());
                    s.message = err;
                    s.is_error_api = true;
                });
            }
        }
    }

    // 3. final state
    update_progress(None);
    crate::state::update_sync_emit(&tenant_id, |s| {
        s.running = false;
        s.current_invoice = None;
    });
}
