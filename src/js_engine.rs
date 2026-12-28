use anyhow::{anyhow, Result};
use rquickjs::{Context, Runtime};
use serde_yaml::Value as YamlValue;

pub fn run_script(script: &str, config: &YamlValue, profile_name: &str) -> Result<YamlValue> {
    let trimmed = script.trim();
    if trimmed.is_empty() {
        return Ok(config.clone());
    }
    // Fast-path skip if default empty stub
    if trimmed.contains("return config;")
        && !trimmed.contains("config.")
        && !trimmed.contains("config[")
        && trimmed.lines().filter(|l| !l.trim().starts_with("//") && !l.trim().is_empty()).count() <= 3
    {
        return Ok(config.clone());
    }

    let config_json = serde_json::to_string(config)?;
    let name_json = serde_json::to_string(profile_name)?;

    let rt = Runtime::new().map_err(|e| anyhow!("init QuickJS runtime failed: {}", e))?;
    rt.set_memory_limit(64 * 1024 * 1024);
    let ctx = Context::full(&rt).map_err(|e| anyhow!("init QuickJS context failed: {}", e))?;

    let output_json: String = ctx.with(|ctx| -> Result<String> {
        let wrapped = format!(
            r#"(function() {{
  {script}
  if (typeof main !== 'function') {{
    throw new Error('Script must define function main(config, profileName)');
  }}
  var __cfg = JSON.parse({config_json});
  var __res = main(__cfg, {name_json});
  return JSON.stringify(__res === undefined ? __cfg : __res);
}})()"#,
            script = script,
            config_json = serde_json::to_string(&config_json)?,
            name_json = name_json,
        );
        let res: String = ctx.eval(wrapped).map_err(|e| {
            let exc = ctx.catch();
            if let Some(obj) = exc.as_object() {
                let msg: String = obj.get("message").unwrap_or_else(|_| e.to_string());
                anyhow!("JS script error: {}", msg)
            } else {
                anyhow!("JS script error: {}", e)
            }
        })?;
        Ok(res)
    })?;

    let json_val: serde_json::Value = serde_json::from_str(&output_json)?;
    let yaml_val: YamlValue = serde_yaml::from_value(serde_yaml::to_value(json_val)?)?;
    Ok(yaml_val)
}
