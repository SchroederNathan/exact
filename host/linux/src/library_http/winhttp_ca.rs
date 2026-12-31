//! Strict in-memory certificate verification against a caller-supplied CA DER on Windows.
//!
//! Used only by tests and local HTTPS benchmarks via `winhttp::open_with_options(Some(ca_der), _)`
//! without modifying the Windows certificate store or weakening product builds.
use std::{collections::HashSet, ffi::c_void, io, ptr, sync::Mutex};

type Hinternet = *mut c_void;
type Bool = i32;

const WINHTTP_OPTION_SERVER_CERT_CONTEXT: u32 = 78;
const X509_ASN_ENCODING: u32 = 0x0000_0001;
const PKCS_7_ASN_ENCODING: u32 = 0x0001_0000;
const CERT_STORE_PROV_MEMORY: *const c_void = 2usize as *const c_void;
const CERT_STORE_ADD_ALWAYS: u32 = 4;
const CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x0000_0004;
const CERT_CHAIN_POLICY_SSL: *const c_void = 4usize as *const c_void;
const AUTHTYPE_SERVER: u32 = 2;

#[repr(C)]
struct CertContext {
    encoding: u32,
    encoded: *const u8,
    encoded_len: u32,
}

#[repr(C)]
struct CertChainEngineConfig {
    cb_size: u32,
    h_restricted_root: *mut c_void,
    h_restricted_trust: *mut c_void,
    h_restricted_other: *mut c_void,
    c_additional_store: u32,
    rgh_additional_store: *mut *mut c_void,
    dw_flags: u32,
    dw_url_retrieval_timeout: u32,
    maximum_cached_certificates: u32,
    cycle_detection_modulus: u32,
    h_exclusive_root: *mut c_void,
    h_exclusive_trusted_people: *mut c_void,
    dw_exclusive_flags: u32,
}

#[repr(C)]
struct CertUsageMatch {
    dw_type: u32,
    c_usage_identifier: u32,
    rgpsz_usage_identifier: *mut *const u8,
}

#[repr(C)]
struct CertChainPara {
    cb_size: u32,
    requested_usage: CertUsageMatch,
}

#[repr(C)]
struct SslExtraCertChainPolicyPara {
    cb_size: u32,
    dw_auth_type: u32,
    fdw_checks: u32,
    pwsz_server_name: *const u16,
}

#[repr(C)]
struct CertChainPolicyPara {
    cb_size: u32,
    dw_flags: u32,
    pv_extra_policy_para: *mut c_void,
}

#[repr(C)]
struct CertChainPolicyStatus {
    cb_size: u32,
    dw_error: u32,
    l_chain_index: i32,
    l_element_index: i32,
    pv_extra_policy_status: *mut c_void,
}

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpQueryOption(
        handle: Hinternet,
        option: u32,
        buffer: *mut c_void,
        buffer_len: *mut u32,
    ) -> Bool;
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CertOpenStore(
        provider: *const c_void,
        encoding: u32,
        crypt_prov: usize,
        flags: u32,
        para: *const c_void,
    ) -> *mut c_void;
    fn CertAddEncodedCertificateToStore(
        store: *mut c_void,
        encoding: u32,
        encoded: *const u8,
        len: u32,
        disposition: u32,
        context: *mut *mut c_void,
    ) -> Bool;
    fn CertCloseStore(store: *mut c_void, flags: u32) -> Bool;
    fn CertCreateCertificateChainEngine(
        config: *const CertChainEngineConfig,
        engine: *mut *mut c_void,
    ) -> Bool;
    fn CertFreeCertificateChainEngine(engine: *mut c_void);
    fn CertGetCertificateChain(
        engine: *mut c_void,
        cert_context: *const c_void,
        time: *const c_void,
        additional_store: *mut c_void,
        para: *const CertChainPara,
        flags: u32,
        reserved: *mut c_void,
        chain_context: *mut *mut c_void,
    ) -> Bool;
    fn CertFreeCertificateChain(chain_context: *mut c_void);
    fn CertVerifyCertificateChainPolicy(
        policy_oid: *const c_void,
        chain_context: *const c_void,
        para: *const CertChainPolicyPara,
        status: *mut CertChainPolicyStatus,
    ) -> Bool;
    fn CertFreeCertificateContext(cert_context: *const c_void) -> Bool;
}

const MAX_VERIFIED_CACHE: usize = 512;

pub(super) struct ExclusiveRoot {
    store: *mut c_void,
    engine: *mut c_void,
    verified: Mutex<HashSet<(Vec<u8>, Vec<u16>)>>,
    verified_hosts: Mutex<HashSet<(Vec<u16>, u16)>>,
}

// SAFETY: CryptoAPI `HCERTSTORE` and `HCERTCHAINENGINE` are thread-safe read-only after init.
unsafe impl Send for ExclusiveRoot {}
unsafe impl Sync for ExclusiveRoot {}

impl ExclusiveRoot {
    pub(super) fn from_der(ca_der: &[u8]) -> Result<Self, String> {
        let store = unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, ptr::null()) };
        if store.is_null() {
            return Err(format!(
                "CertOpenStore failed: {}",
                io::Error::last_os_error()
            ));
        }
        let ca_len = u32::try_from(ca_der.len())
            .map_err(|_| "CA certificate exceeds u32 length".to_owned())?;
        let added = unsafe {
            CertAddEncodedCertificateToStore(
                store,
                X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
                ca_der.as_ptr(),
                ca_len,
                CERT_STORE_ADD_ALWAYS,
                ptr::null_mut(),
            )
        };
        if added == 0 {
            let err = io::Error::last_os_error();
            unsafe { CertCloseStore(store, 0) };
            return Err(format!("CertAddEncodedCertificateToStore failed: {err}"));
        }
        let config = CertChainEngineConfig {
            cb_size: std::mem::size_of::<CertChainEngineConfig>() as u32,
            h_restricted_root: ptr::null_mut(),
            h_restricted_trust: ptr::null_mut(),
            h_restricted_other: ptr::null_mut(),
            c_additional_store: 0,
            rgh_additional_store: ptr::null_mut(),
            dw_flags: 0,
            dw_url_retrieval_timeout: 0,
            maximum_cached_certificates: 0,
            cycle_detection_modulus: 0,
            h_exclusive_root: store,
            h_exclusive_trusted_people: ptr::null_mut(),
            dw_exclusive_flags: 0,
        };
        let mut engine: *mut c_void = ptr::null_mut();
        let ok = unsafe { CertCreateCertificateChainEngine(&config, &mut engine) };
        if ok == 0 || engine.is_null() {
            let err = io::Error::last_os_error();
            unsafe { CertCloseStore(store, 0) };
            return Err(format!("CertCreateCertificateChainEngine failed: {err}"));
        }
        Ok(Self {
            store,
            engine,
            verified: Mutex::new(HashSet::new()),
            verified_hosts: Mutex::new(HashSet::new()),
        })
    }

    pub(super) fn host_verified(&self, host_wide: &[u16], port: u16) -> bool {
        self.verified_hosts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&(host_wide.to_vec(), port))
    }

    pub(super) fn verify_request_cert(
        &self,
        h_request: Hinternet,
        host_wide: &[u16],
        port: u16,
    ) -> Result<(), String> {
        let mut cert_ctx: *const c_void = ptr::null();
        let mut len = std::mem::size_of::<*const c_void>() as u32;
        let ok = unsafe {
            WinHttpQueryOption(
                h_request,
                WINHTTP_OPTION_SERVER_CERT_CONTEXT,
                (&raw mut cert_ctx).cast(),
                &mut len,
            )
        };
        if ok == 0 || cert_ctx.is_null() {
            return Err("TLS certificate unavailable".into());
        }
        let cert_der = unsafe {
            let ctx = &*cert_ctx.cast::<CertContext>();
            if ctx.encoded.is_null() || ctx.encoded_len == 0 {
                CertFreeCertificateContext(cert_ctx);
                return Err("TLS certificate unavailable".into());
            }
            std::slice::from_raw_parts(ctx.encoded, ctx.encoded_len as usize).to_vec()
        };
        let cache_key = (cert_der, host_wide.to_vec());
        if self
            .verified
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&cache_key)
        {
            unsafe { CertFreeCertificateContext(cert_ctx) };
            let mut vh = self
                .verified_hosts
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if vh.len() >= MAX_VERIFIED_CACHE {
                vh.clear();
            }
            vh.insert((host_wide.to_vec(), port));
            return Ok(());
        }
        let para = CertChainPara {
            cb_size: std::mem::size_of::<CertChainPara>() as u32,
            requested_usage: CertUsageMatch {
                dw_type: 0,
                c_usage_identifier: 0,
                rgpsz_usage_identifier: ptr::null_mut(),
            },
        };
        let mut chain: *mut c_void = ptr::null_mut();
        let got = unsafe {
            CertGetCertificateChain(
                self.engine,
                cert_ctx,
                ptr::null(),
                ptr::null_mut(),
                &para,
                CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
                ptr::null_mut(),
                &mut chain,
            )
        };
        unsafe { CertFreeCertificateContext(cert_ctx) };
        if got == 0 || chain.is_null() {
            return Err("TLS certificate chain build failed".into());
        }
        let mut extra = SslExtraCertChainPolicyPara {
            cb_size: std::mem::size_of::<SslExtraCertChainPolicyPara>() as u32,
            dw_auth_type: AUTHTYPE_SERVER,
            fdw_checks: 0,
            pwsz_server_name: host_wide.as_ptr(),
        };
        let policy_para = CertChainPolicyPara {
            cb_size: std::mem::size_of::<CertChainPolicyPara>() as u32,
            dw_flags: 0,
            pv_extra_policy_para: (&raw mut extra).cast(),
        };
        let mut status = CertChainPolicyStatus {
            cb_size: std::mem::size_of::<CertChainPolicyStatus>() as u32,
            dw_error: 0,
            l_chain_index: 0,
            l_element_index: 0,
            pv_extra_policy_status: ptr::null_mut(),
        };
        let verified = unsafe {
            CertVerifyCertificateChainPolicy(
                CERT_CHAIN_POLICY_SSL,
                chain,
                &policy_para,
                &mut status,
            )
        };
        unsafe { CertFreeCertificateChain(chain) };
        if verified == 0 || status.dw_error != 0 {
            return Err(format!(
                "TLS certificate rejected (0x{:08x})",
                status.dw_error
            ));
        }
        {
            let mut verified = self.verified.lock().unwrap_or_else(|e| e.into_inner());
            if verified.len() >= MAX_VERIFIED_CACHE {
                verified.clear();
            }
            verified.insert(cache_key);
        }
        {
            let mut vh = self
                .verified_hosts
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if vh.len() >= MAX_VERIFIED_CACHE {
                vh.clear();
            }
            vh.insert((host_wide.to_vec(), port));
        }
        Ok(())
    }
}

impl Drop for ExclusiveRoot {
    fn drop(&mut self) {
        unsafe {
            CertFreeCertificateChainEngine(self.engine);
            CertCloseStore(self.store, 0);
        }
    }
}
