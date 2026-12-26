import core from './core'
import app from './app'
import admin from './admin'
import adminAccessKeys from './adminAccessKeys'
import mcp from './mcp'

export default {
  ...core,
  ...app,
  admin,
  adminAccessKeys,
  mcp,
}
