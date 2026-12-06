#!/usr/bin/env node
const { main } = require('./core');
main(process.argv.slice(2)).then(code => { process.exitCode = code; }).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
