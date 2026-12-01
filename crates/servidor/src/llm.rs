//! Cliente HTTP opcional compatible con el estándar OpenAI (`/chat/completions`).
//!
//! Funciona tanto con motores locales (Ollama, LM Studio, `llama.cpp`, MLX) como
//! con APIs en la nube OpenAI-compatible (Google Gemini API, OpenAI, Groq).
//! Si `FINANZAS_LLM_URL` no está definida, queda desactivado (cero llamadas externas).

use std::collections::HashMap;
use std::env;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const TIMEOUT_SEGUNDOS: u64 = 30;
const MAX_HISTORIAL: usize = 10;

const PROMPT_SISTEMA_BASE: &str = "\
Eres un asistente práctico y directo de control de gastos personales. \
Responde en español, de forma concisa y accionable, usando ÚNICAMENTE las cifras \
ya calculadas en el bloque de contexto financiero adjunto. \
No inventes números ni supongas datos que no aparezcan en el contexto. \
Cuando te pregunten si pueden permitirse un gasto, compáralo explícitamente con el \
margen libre mensual y el impacto en meses sobre sus metas.";

/// Configuración del proveedor LLM leída desde variables de entorno.
#[derive(Clone)]
pub struct ConfigLlm {
    pub url_base: String,
    pub modelo: String,
    pub api_key: Option<String>,
}

/// Estado público del asistente expuesto al frontend (nunca incluye claves ni URLs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EstadoLlm {
    pub activo: bool,
    pub modelo: Option<String>,
    pub proveedor_local: bool,
}

/// Turno de conversación enviado por el frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MensajeChat {
    pub rol: String,
    pub contenido: String,
}

#[derive(Serialize)]
struct MensajeOpenAi<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct PeticionChat<'a> {
    model: &'a str,
    messages: Vec<MensajeOpenAi<'a>>,
    temperature: f32,
}

#[derive(Deserialize)]
struct RespuestaOpenAi {
    choices: Vec<OpcionOpenAi>,
}

#[derive(Deserialize)]
struct OpcionOpenAi {
    message: ContenidoOpenAi,
}

#[derive(Deserialize)]
struct ContenidoOpenAi {
    content: Option<String>,
}

impl ConfigLlm {
    /// Lee la configuración priorizando variables de entorno del proceso y, si no
    /// existen, los valores cargados desde `.env`. Devuelve `None` si
    /// `FINANZAS_LLM_URL` no está definida o está vacía (modo offline por defecto).
    pub fn desde_entorno_con(env_archivo: &HashMap<String, String>) -> Option<Self> {
        let leer = |clave: &str| -> Option<String> {
            env::var(clave)
                .ok()
                .or_else(|| env_archivo.get(clave).cloned())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let url_limpia = leer("FINANZAS_LLM_URL")?.trim_end_matches('/').to_string();
        if url_limpia.is_empty() {
            return None;
        }

        let local = es_url_local(&url_limpia);
        let modelo = leer("FINANZAS_LLM_MODEL").unwrap_or_else(|| {
            if local {
                "llama3.2:3b".to_string()
            } else {
                "gemini-3.8-flash".to_string()
            }
        });

        let api_key = leer("FINANZAS_LLM_API_KEY");

        Some(Self {
            url_base: url_limpia,
            modelo,
            api_key,
        })
    }

    pub fn estado(&self) -> EstadoLlm {
        EstadoLlm {
            activo: true,
            modelo: Some(self.modelo.clone()),
            proveedor_local: es_url_local(&self.url_base),
        }
    }
}

pub fn estado_desactivado() -> EstadoLlm {
    EstadoLlm {
        activo: false,
        modelo: None,
        proveedor_local: true,
    }
}

fn es_url_local(url: &str) -> bool {
    let baja = url.to_ascii_lowercase();
    baja.starts_with("http://127.0.0.1")
        || baja.starts_with("http://localhost")
        || baja.starts_with("http://[::1]")
}

fn recortar_historial(historial: &[MensajeChat]) -> &[MensajeChat] {
    if historial.len() > MAX_HISTORIAL {
        &historial[historial.len() - MAX_HISTORIAL..]
    } else {
        historial
    }
}

fn extraer_texto_respuesta(cuerpo: &str) -> Result<String, String> {
    let parsed: RespuestaOpenAi = serde_json::from_str(cuerpo)
        .map_err(|_| "la respuesta del proveedor IA no tiene formato OpenAI válido".to_string())?;

    parsed
        .choices
        .into_iter()
        .next()
        .and_then(|c| c.message.content)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "el proveedor IA devolvió una respuesta vacía".to_string())
}

fn construir_endpoint_chat(url_base: &str) -> String {
    let limpia = url_base.trim().trim_end_matches('/');
    if limpia.ends_with("/chat/completions") {
        limpia.to_string()
    } else {
        format!("{limpia}/chat/completions")
    }
}

fn extraer_mensaje_error(cuerpo: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(cuerpo).ok()?;
    let msg = val
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .or_else(|| {
            val.as_array()
                .and_then(|arr| arr.first())
                .and_then(|v| v.get("error"))
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
        })?;
    let limpio = msg.trim();
    if limpio.is_empty() {
        return None;
    }
    Some(limpio.chars().take(200).collect())
}

/// Envía una pregunta conversacional al proveedor OpenAI-compatible adjuntando
/// únicamente el contexto financiero agregado calculado por `nucleo`.
pub async fn conversar(
    config: &ConfigLlm,
    contexto_financiero: &str,
    historial: &[MensajeChat],
    mensaje_usuario: &str,
) -> Result<String, String> {
    let cliente = reqwest::Client::builder()
        .timeout(Duration::from_secs(TIMEOUT_SEGUNDOS))
        .build()
        .map_err(|_| "no se pudo inicializar el cliente HTTP para el asistente".to_string())?;

    let sistema = format!("{PROMPT_SISTEMA_BASE}\n\n{contexto_financiero}");
    let mut mensajes = Vec::with_capacity(MAX_HISTORIAL + 2);
    mensajes.push(MensajeOpenAi {
        role: "system",
        content: &sistema,
    });

    for turno in recortar_historial(historial) {
        let rol = match turno.rol.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        if !turno.contenido.trim().is_empty() {
            mensajes.push(MensajeOpenAi {
                role: rol,
                content: turno.contenido.as_str(),
            });
        }
    }

    mensajes.push(MensajeOpenAi {
        role: "user",
        content: mensaje_usuario,
    });

    let endpoint = construir_endpoint_chat(&config.url_base);
    let mut peticion = cliente.post(&endpoint).json(&PeticionChat {
        model: &config.modelo,
        messages: mensajes,
        temperature: 0.2,
    });

    if let Some(clave) = &config.api_key {
        peticion = peticion.bearer_auth(clave);
    }

    let respuesta = peticion.send().await.map_err(|err| {
        let sin_url = err.without_url();
        eprintln!("POST /asistente/chat error_red={sin_url}");
        if sin_url.is_timeout() {
            "tiempo de espera agotado al conectar con el proveedor IA (30 s)".to_string()
        } else {
            format!("no se pudo conectar con el proveedor IA: {sin_url}")
        }
    })?;

    let status = respuesta.status();
    let cuerpo = respuesta
        .text()
        .await
        .map_err(|_| "error al leer la respuesta del proveedor IA".to_string())?;

    if !status.is_success() {
        let detalle = extraer_mensaje_error(&cuerpo)
            .map(|m| format!(": {m}"))
            .unwrap_or_default();
        return Err(format!(
            "el proveedor IA respondió con error HTTP {}{}",
            status.as_u16(),
            detalle
        ));
    }

    extraer_texto_respuesta(&cuerpo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_url_local_frente_a_nube() {
        assert!(es_url_local("http://127.0.0.1:11434/v1"));
        assert!(es_url_local("http://localhost:1234/v1"));
        assert!(!es_url_local(
            "https://generativelanguage.googleapis.com/v1beta/openai"
        ));
    }

    #[test]
    fn recorta_historial_a_maximo_permitido() {
        let turnos: Vec<MensajeChat> = (0..15)
            .map(|i| MensajeChat {
                rol: "user".to_string(),
                contenido: format!("m{i}"),
            })
            .collect();
        let rec = recortar_historial(&turnos);
        assert_eq!(rec.len(), MAX_HISTORIAL);
        assert_eq!(rec[0].contenido, "m5");
    }

    #[test]
    fn parsea_respuesta_openai_compatible() {
        let json = r#"{"choices":[{"message":{"content":"  Puedes ahorrar 200 EUR/mes.  "}}]}"#;
        assert_eq!(
            extraer_texto_respuesta(json).as_deref(),
            Ok("Puedes ahorrar 200 EUR/mes.")
        );
        assert!(extraer_texto_respuesta(r#"{"choices":[]}"#).is_err());
    }

    #[test]
    fn no_duplica_chat_completions_y_extrae_error_de_proveedor() {
        assert_eq!(
            construir_endpoint_chat("https://ejemplo.test/v1beta/openai/"),
            "https://ejemplo.test/v1beta/openai/chat/completions"
        );
        assert_eq!(
            construir_endpoint_chat("https://ejemplo.test/v1beta/openai/chat/completions"),
            "https://ejemplo.test/v1beta/openai/chat/completions"
        );
        assert_eq!(
            extraer_mensaje_error(r#"{"error":{"message":"Model not found"}}"#).as_deref(),
            Some("Model not found")
        );
    }
}
