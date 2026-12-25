import { IPdfProgress } from "../pages/PreviewReport";
import Progress from "../components/Progress";
export interface IInvoice {
    general: {
        version?: string;
        invoiceName?: string;
        invoiceForm?: string;
        invoiceSeries?: string;
        invoiceNumber?: string;
        issueDate?: string;
        currency?: string;
        exchangeRate?: number;
        paymentMethod?: string;
        taxAuthorityCode?: string;
    };

    seller: {
        name?: string;
        taxCode?: string;
        address?: string;
        phone?: string;
    };

    buyer: {
        name?: string;
        taxCode?: string;
        address?: string;
    };

    items: IInvoiceItem[];
    taxItems: ITaxItem[],
    payment: {
        totalBeforeTax?: number;
        totalDiscount?: number;
        totalTax?: number;
        totalPayment?: number;
        totalPaymentInWords?: string;
    };

    qrCode?: string;
    taxAuthorityCode?: string;
}

export interface IInvoiceItem {
    index: number;
    code?: string;
    name?: string;
    unit?: string;
    quantity?: number;
    unitPrice?: number;
    discountRate?: number;
    discountAmount?: number;
    amount?: number;
    taxRate?: string;
}

export interface ITaxItem {
    taxRate?: string;
    amount?: number;
    taxAmount?: number;
}

interface InvoicePreviewProps {
    urlPdf?: string | null;
    progress: IPdfProgress
}

export function InvoicePreview({
    urlPdf,
    progress
}: InvoicePreviewProps) {
    return (
        <div className="h-full">
            {urlPdf ? (
                <iframe src={urlPdf} title="Hóa đơn" className="h-full w-full" />
            ) : (
                <div className="mx-auto flex h-full max-w-80 flex-col justify-center gap-2 px-4">
                    <Progress
                        message={progress.message}
                        value={progress.current}
                        total={progress.total}
                    />
                </div>
            )}
        </div>
    );
}
