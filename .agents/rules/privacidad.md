---
trigger: always_on
---

# Privacidad de los datos

- Todo lo que un agente lee puede enviarse al modelo, así que los datos bancarios reales no deben estar nunca en el workspace ni en el repositorio.
- Desarrolla y prueba solo con `fixtures/`: archivos sintéticos con las mismas columnas que cada banco.
- Si un parser falla con un archivo real, comparte solo el mensaje de error y la estructura de la fila con los valores cambiados, nunca los importes ni los conceptos reales.
- Los logs no imprimen importes, conceptos ni IBAN. Registran recuentos, nombres de columna y números de fila.
- El servidor se enlaza a `127.0.0.1` y no abre CORS.
- Antes de cada commit, comprueba que no se añaden `*.db`, CSV, XLSX ni PDF fuera de `fixtures/`.
