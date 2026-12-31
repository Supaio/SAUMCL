import i18next from "i18next";
import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import vm from "node:vm";
import ts from "typescript";

const source = ts.transpileModule(
  fs.readFileSync(
    new URL("../../src/utils/response.ts", import.meta.url),
    "utf8"
  ),
  {
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
    },
  }
).outputText;

for (const lang of ["zh-Hans", "zh-Hant", "en"]) {
  test(`service errors show localized guidance without internal details (${lang})`, async () => {
    const translation = JSON.parse(
      fs.readFileSync(
        new URL(`../../src/locales/${lang}.json`, import.meta.url)
      )
    );
    const i18n = i18next.createInstance();
    await i18n.init({ lng: lang, resources: { [lang]: { translation } } });
    const context = {
      exports: {},
      require(name) {
        if (name === "i18next") return i18n;
        if (name === "@/utils/env") return { isDev: false };
        if (name === "@/utils/logging") return { logger: { error() {} } };
        throw new Error(`Unexpected module: ${name}`);
      },
    };
    vm.runInNewContext(source, context);
    const fail = (error, method = "validateSelectedPlayer") => {
      const descriptor = { value: () => Promise.reject(error) };
      context.exports.responseHandler("launch")({}, method, descriptor);
      return descriptor.value();
    };

    const copy = translation.Services.launch.validateSelectedPlayer.error;
    const expired = await fail("EXPIRED");
    assert.equal(expired.message, copy.title);
    assert.equal(expired.details, copy.description.EXPIRED);
    assert.equal(expired.raw_error, "EXPIRED");
    for (const error of [
      "NEW_BACKEND_ERROR",
      new Error("untranslated details"),
    ]) {
      const failure = await fail(error);
      assert.equal(failure.message, copy.title);
      assert.equal(failure.details, "");
      assert.equal(failure.raw_error, error);
    }
    const fallback = await fail("UNMAPPED", "unknownAction");
    assert.equal(fallback.message, translation.General.operationFailed);
    assert.equal(fallback.details, "");
  });
}
