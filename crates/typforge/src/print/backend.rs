use crate::print::{PrintError, PrintPlan, TempPdfFile};
use std::process::Command;
use std::sync::Arc;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrinterInfo {
    pub id: String,
    pub display_name: String,
    pub is_default: bool,
}

pub trait PrintBackend: Send + Sync {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError>;
    fn submit_pdf(&self, plan: &PrintPlan, pdf_bytes: &[u8]) -> Result<(), PrintError>;
}

/// Returns the platform OS spooler backend.
pub fn default_print_backend() -> Arc<dyn PrintBackend> {
    Arc::new(OsPrintBackend)
}

/// Export-only fallback used for headless tests or environments without spoolers.
//??I have removed this from print::modal::new() and now unsure if I should completly remove NoopPrintBackent??
#[derive(Debug, Default)]
pub struct NoopPrintBackend;

impl PrintBackend for NoopPrintBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        Ok(vec![PrinterInfo {
            id: "export-pdf".to_string(),
            display_name: "Save as PDF (Export Only)".to_string(),
            is_default: true,
        }])
    }

    fn submit_pdf(&self, _plan: &PrintPlan, _pdf_bytes: &[u8]) -> Result<(), PrintError> {
        Err(PrintError::Unsupported(
            "OS print spooling is not available; use Save as PDF.".to_string(),
        ))
    }
}

/// Cross-platform OS print spooler (`lpstat`/`lp` on macOS & Linux, PowerShell on Windows).
#[derive(Debug, Default)]
pub struct OsPrintBackend;

impl PrintBackend for OsPrintBackend {
    fn list_printers(&self) -> Result<Vec<PrinterInfo>, PrintError> {
        #[cfg(target_os = "windows")]
        {
            list_printers_windows()
        }
        #[cfg(unix)]
        {
            list_printers_cups()
        }
        #[cfg(not(any(target_os = "windows", unix)))]
        {
            NoopPrintBackend.list_printers()
        }
    }

    fn submit_pdf(&self, plan: &PrintPlan, pdf_bytes: &[u8]) -> Result<(), PrintError> {
        if pdf_bytes.is_empty() {
            return Err(PrintError::Spooler("Cannot print an empty PDF".to_string()));
        }

        #[cfg(target_os = "windows")]
        {
            submit_pdf_windows(plan, pdf_bytes)
        }
        #[cfg(unix)]
        {
            submit_pdf_cups(plan, pdf_bytes)
        }
        #[cfg(not(any(target_os = "windows", unix)))]
        {
            NoopPrintBackend.submit_pdf(plan, pdf_bytes)
        }
    }
}

// ─────────────────────────── Pure Output Parsers ───────────────────────────

#[cfg(any(unix, test))]
pub fn parse_lpstat_output(default_out: &str, printers_out: &str) -> Vec<PrinterInfo> {
    let default_name = default_out
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("system default destination:")
                .or_else(|| trimmed.strip_prefix("default destination:"))
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string);

    let mut printers = Vec::new();
    for line in printers_out.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("printer ") else {
            continue;
        };
        let Some(name) = rest.split_whitespace().next() else {
            continue;
        };
        if name.is_empty() || printers.iter().any(|p: &PrinterInfo| p.id == name) {
            continue;
        }
        let is_default = default_name.as_deref() == Some(name);
        printers.push(PrinterInfo {
            id: name.to_string(),
            display_name: if is_default {
                format!("{name} (Default)")
            } else {
                name.to_string()
            },
            is_default,
        });
    }

    printers
}

pub fn parse_windows_printers_output(stdout: &str) -> Vec<PrinterInfo> {
    let mut printers = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((default_flag, name)) = trimmed.split_once('|') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || printers.iter().any(|p: &PrinterInfo| p.id == name) {
            continue;
        }
        let is_default = default_flag.trim().eq_ignore_ascii_case("true");
        printers.push(PrinterInfo {
            id: name.to_string(),
            display_name: if is_default {
                format!("{name} (Default)")
            } else {
                name.to_string()
            },
            is_default,
        });
    }
    printers
}

// ─────────────────────────── Unix (macOS / Linux CUPS) ───────────────────────────

#[cfg(unix)]
fn list_printers_cups() -> Result<Vec<PrinterInfo>, PrintError> {
    let default_out = Command::new("lpstat")
        .arg("-d")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();

    let printers_out = Command::new("lpstat")
        .arg("-p")
        .output()
        .map_err(|e| PrintError::Spooler(format!("Failed to run lpstat: {e}")))?;

    if !printers_out.status.success() {
        let stderr = String::from_utf8_lossy(&printers_out.stderr);
        if stderr.contains("No destinations added") {
            return Ok(Vec::new());
        }
        return Err(PrintError::Spooler(format!(
            "lpstat failed: {}",
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&printers_out.stdout);
    Ok(parse_lpstat_output(&default_out, &stdout))
}

#[cfg(unix)]
fn submit_pdf_cups(plan: &PrintPlan, pdf_bytes: &[u8]) -> Result<(), PrintError> {
    let temp = TempPdfFile::write(pdf_bytes, "spool")?;
    let mut cmd = Command::new("lp");

    if let Some(printer_id) = &plan.printer_id
        && !printer_id.is_empty()
    {
        cmd.arg("-d").arg(printer_id);
    }

    let copies = plan.copies.max(1);
    if copies > 1 {
        cmd.arg("-n").arg(copies.to_string());
        cmd.arg("-o").arg(if plan.collate {
            "Collate=True"
        } else {
            "Collate=False"
        });
    }

    cmd.arg("-t").arg("TypForge Document");
    cmd.arg(temp.path());

    let output = cmd
        .output()
        .map_err(|e| PrintError::Spooler(format!("Failed to launch lp: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(PrintError::Spooler(format!(
            "lp failed ({}): {}",
            output.status,
            stderr.trim()
        )));
    }

    Ok(())
}

// ─────────────────────────── Windows Spooler ───────────────────────────

#[cfg(target_os = "windows")]
fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(target_os = "windows")]
fn list_printers_windows() -> Result<Vec<PrinterInfo>, PrintError> {
    let script = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
        Get-CimInstance -ClassName Win32_Printer | \
        ForEach-Object { \"$($_.Default)|$($_.Name)\" }";

    let output = Command::new("powershell")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .map_err(|e| PrintError::Spooler(format!("Failed to query Windows printers: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(PrintError::Spooler(format!(
            "Printer query failed: {}",
            stderr.trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_windows_printers_output(&stdout))
}

#[cfg(target_os = "windows")]
fn submit_pdf_windows(plan: &PrintPlan, pdf_bytes: &[u8]) -> Result<(), PrintError> {
    let temp = TempPdfFile::write(pdf_bytes, "spool")?;
    let path_str = ps_single_quote(&temp.path().to_string_lossy());
    let copies = usize::from(plan.copies.max(1));

    let script = match &plan.printer_id {
        Some(printer_id) if !printer_id.is_empty() => {
            let escaped_printer = ps_single_quote(printer_id);
            format!(
                "$p = Start-Process -FilePath '{path_str}' -Verb PrintTo -ArgumentList '\"{escaped_printer}\"' -PassThru -ErrorAction Stop; \
                 if ($p) {{ $null = $p.WaitForExit(15000) }}"
            )
        }
        _ => format!(
            "$p = Start-Process -FilePath '{path_str}' -Verb Print -PassThru -ErrorAction Stop; \
             if ($p) {{ $null = $p.WaitForExit(15000) }}"
        ),
    };

    for _ in 0..copies {
        let output = Command::new("powershell")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .map_err(|e| PrintError::Spooler(format!("Failed to invoke Windows print: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(PrintError::Spooler(format!(
                "Windows print failed (ensure a PDF viewer print handler is installed, or use Save as PDF): {}",
                stderr.trim()
            )));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cups_lpstat_printers() {
        let default_out = "system default destination: Office_Laser\n";
        let printers_out = "\
printer Brother_HL is idle.  enabled since Mon 01 Jan 2026
printer Office_Laser now printing Office_Laser-12.  enabled since Mon 01 Jan 2026
";
        let parsed = parse_lpstat_output(default_out, printers_out);
        assert_eq!(
            parsed,
            vec![
                PrinterInfo {
                    id: "Brother_HL".to_string(),
                    display_name: "Brother_HL".to_string(),
                    is_default: false,
                },
                PrinterInfo {
                    id: "Office_Laser".to_string(),
                    display_name: "Office_Laser (Default)".to_string(),
                    is_default: true,
                },
            ]
        );
    }

    #[test]
    fn parses_windows_cim_printers() {
        let stdout = "\
False|Microsoft Print to PDF
True|HP LaserJet Pro MFP
False|
";
        let parsed = parse_windows_printers_output(stdout);
        assert_eq!(
            parsed,
            vec![
                PrinterInfo {
                    id: "Microsoft Print to PDF".to_string(),
                    display_name: "Microsoft Print to PDF".to_string(),
                    is_default: false,
                },
                PrinterInfo {
                    id: "HP LaserJet Pro MFP".to_string(),
                    display_name: "HP LaserJet Pro MFP (Default)".to_string(),
                    is_default: true,
                },
            ]
        );
    }
}
