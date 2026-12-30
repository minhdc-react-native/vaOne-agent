import type { IInvoice, IInvoiceItem, ITaxItem } from "./InvoicePreview";
import { toNumber, toStringValue } from "./parseInvoiceXml";

/** Dựng dữ liệu xem in từ JSON của cơ quan thuế, dùng khi hóa đơn không có XML. */
export function parseInvoiceJson(json: string | null | undefined): IInvoice | null {
    let raw: any;
    try {
        raw = JSON.parse(json ?? "");
    } catch {
        return null;
    }
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;

    const lines: any[] = Array.isArray(raw.hdhhdvu) ? raw.hdhhdvu : [];
    const taxAuthorityCode = text(raw.mhdon, raw.MCCQT);

    return {
        general: {
            version: text(raw.pban),
            invoiceName: text(raw.thdon, raw.tlhdon),
            invoiceForm: text(raw.khmshdon),
            invoiceSeries: text(raw.khhdon),
            invoiceNumber: text(raw.shdon),
            issueDate: toVietnamDate(raw.tdlap),
            currency: text(raw.dvtte),
            exchangeRate: toNumber(raw.tgia),
            // htttoan chỉ là mã số, tên hình thức nằm ở thtttoan.
            paymentMethod: text(raw.thtttoan),
            taxAuthorityCode,
        },
        seller: {
            name: text(raw.nbten),
            taxCode: text(raw.nbmst),
            address: text(raw.nbdchi),
            phone: text(raw.nbsdthoai),
        },
        buyer: {
            name: text(raw.nmten, raw.nmtnmua),
            taxCode: text(raw.nmmst),
            address: text(raw.nmdchi),
        },
        items: lines.map(toItem),
        taxItems: toTaxItems(raw, lines),
        payment: {
            totalBeforeTax: toNumber(raw.tgtcthue),
            totalDiscount: toNumber(raw.ttcktmai),
            totalTax: toNumber(raw.tgtthue),
            totalPayment: toNumber(raw.tgtttbso),
            totalPaymentInWords: text(raw.tgtttbchu),
        },
        qrCode: text(raw.qrcode),
        taxAuthorityCode,
    };
}

function toItem(line: any, index: number): IInvoiceItem {
    return {
        index: toNumber(line?.stt) ?? index + 1,
        code: text(line?.mhhdvu),
        name: text(line?.ten),
        unit: text(line?.dvtinh),
        quantity: toNumber(line?.sluong),
        unitPrice: toNumber(line?.dgia),
        discountRate: toNumber(line?.tlckhau),
        discountAmount: toNumber(line?.stckhau),
        amount: toNumber(line?.thtien),
        taxRate: rateLabel(line),
    };
}

/** Bảng thuế theo thuế suất; cơ quan thuế có thể trả rỗng, khi đó gộp từ các dòng hàng. */
function toTaxItems(raw: any, lines: any[]): ITaxItem[] {
    if (Array.isArray(raw.thttltsuat) && raw.thttltsuat.length > 0) {
        return raw.thttltsuat.map((rate: any) => ({
            taxRate: text(rate?.tsuat),
            amount: toNumber(rate?.thtien),
            taxAmount: toNumber(rate?.tthue),
        }));
    }

    const groups = new Map<string, { amount: number; taxAmount: number }>();
    for (const line of lines) {
        const taxRate = rateLabel(line);
        // tchat 4 là dòng ghi chú, không có tiền.
        if (!taxRate || Number(line?.tchat) === 4) continue;

        const amount = toNumber(line?.thtien) ?? 0;
        const taxAmount = toNumber(line?.tthue) ?? amount * (toNumber(line?.tsuat) ?? 0);
        // tchat 3 là dòng chiết khấu, trừ vào tiền hàng.
        const signed = (value: number) => Number(line?.tchat) === 3 ? -Math.abs(value) : value;

        const group = groups.get(taxRate) ?? { amount: 0, taxAmount: 0 };
        group.amount += signed(amount);
        group.taxAmount += signed(taxAmount);
        groups.set(taxRate, group);
    }

    // Chỉ có một thuế suất thì lấy đúng số tổng của hóa đơn, tránh lệch do làm tròn.
    const single = groups.size === 1;
    return Array.from(groups, ([taxRate, group]) => ({
        taxRate,
        amount: (single ? toNumber(raw.tgtcthue) : undefined) ?? round(group.amount),
        taxAmount: (single ? toNumber(raw.tgtthue) : undefined) ?? round(group.taxAmount),
    }));
}

function rateLabel(line: any): string | undefined {
    const label = text(line?.ltsuat);
    if (label) return label;

    // Không suy ra "0%" từ số 0: có thể là không chịu thuế.
    const rate = toNumber(line?.tsuat);
    return rate ? `${round(rate * 100)}%` : undefined;
}

/** Cơ quan thuế trả giờ UTC: 17:00Z là 0 giờ ngày hôm sau ở Việt Nam. */
function toVietnamDate(value: unknown): string | undefined {
    const date = text(value);
    if (!date || !/T.*(Z|[+-]\d{2}:?\d{2})$/.test(date)) return date?.slice(0, 10);

    const time = Date.parse(date);
    return Number.isNaN(time)
        ? date.slice(0, 10)
        : new Date(time + 7 * 60 * 60 * 1000).toISOString().slice(0, 10);
}

/** Giá trị chữ đầu tiên không rỗng. */
function text(...values: unknown[]): string | undefined {
    for (const value of values) {
        const result = toStringValue(value);
        if (result) return result;
    }
    return undefined;
}

function round(value: number): number {
    return Math.round(value * 100) / 100;
}
