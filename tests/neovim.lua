-- Copyright 2026 Alexandre Mahdhaoui
--
-- Licensed under the Apache License, Version 2.0 (the "License");
-- you may not use this file except in compliance with the License.
-- You may obtain a copy of the License at
--
--     http://www.apache.org/licenses/LICENSE-2.0
--
-- Unless required by applicable law or agreed to in writing, software
-- distributed under the License is distributed on an "AS IS" BASIS,
-- WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
-- See the License for the specific language governing permissions and
-- limitations under the License.


local project, program = vim.env.PROJECT, vim.env.MENU
local ended

local function attach(buffer)
  local handled = vim.api.nvim_buf_get_name(buffer):match('menu%.yaml$') or vim.api.nvim_buf_get_name(buffer):match('/weeks/')
  if handled then
    vim.lsp.start({
      name = 'menu',
      cmd = { program, 'lsp' },
      root_dir = project,
      on_exit = function(code) ended = code end,
    }, { bufnr = buffer })
  end
end

local function say(text) io.write(text .. '\n') end

local function open(file)
  vim.cmd.edit(vim.fn.fnameescape(project .. '/' .. file))
  attach(0)
end

local function ask(method, row, column)
  vim.api.nvim_win_set_cursor(0, { row, column - 1 })
  local client = vim.lsp.get_clients({ bufnr = 0 })[1]
  local params = vim.lsp.util.make_position_params(0, client.offset_encoding)
  return client:request_sync(method, params, 5000, 0).result
end

local function wait_for_count(count)
  vim.wait(5000, function() return #vim.diagnostic.get(0) == count end, 10)
end

open('weeks/one.yaml')
vim.wait(5000, function() return #vim.lsp.get_clients({ bufnr = 0 }) == 1 and vim.lsp.get_clients()[1].initialized end, 10)
wait_for_count(2)
for _, found in ipairs(vim.diagnostic.get(0)) do
  say(('%d:%d-%d %s'):format(found.lnum + 1, found.col + 1, found.end_col + 1, found.message))
end

vim.api.nvim_buf_set_lines(0, 1, 4, false, { 'monday: stew', 'cook: Ada' })
wait_for_count(0)
say('after the repair: ' .. #vim.diagnostic.get(0))

local function labels(items, form)
  local words = {}
  for _, item in ipairs(items) do words[#words + 1] = form(item) end
  return table.concat(words, form({ label = '', detail = '' }) == '' and ' ' or ', ')
end

say('completion: ' .. labels(ask('textDocument/completion', 2, 9), function(item) return item.label end))

local place = ask('textDocument/definition', 2, 10)[1]

open('menu.yaml')
vim.api.nvim_buf_set_lines(0, 1, 5, false, { '  soup:', '    ', '  stew: [ }' })
say('completion after a wrong line below: '
  .. labels(ask('textDocument/completion', 3, 5), function(item) return item.label .. ': ' .. item.detail end))

say(('jump: %s line %d column %d'):format(place.uri:match('[^/]+$'), place.range.start.line + 1, place.range.start.character + 1))

open('other.yaml')
say('clients of a foreign file: ' .. #vim.lsp.get_clients({ bufnr = 0 }))

vim.lsp.get_clients()[1]:stop()
vim.wait(5000, function() return ended ~= nil end, 10)
say('the server ended with ' .. tostring(ended))
vim.cmd('qa!')
