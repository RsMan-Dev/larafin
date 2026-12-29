//! What an extension may call on the host: one file per group of functions, and the trait they implement at the foot of this file.

mod accounts;
mod audio;
mod cache;
mod ffmpeg;
mod http;
mod jobs;
mod media;
mod messages;
mod segments;
mod storage;
mod streams;
mod system;
mod texts;

pub(crate) use segments::replace_segments;
pub(crate) use texts::language;

use crate::bindings::larafin;
use crate::bindings::larafin::extension::types::{Frame, LogLevel, Mail, Request, Response, Segment};
use crate::host::state::State;

impl larafin::extension::host::Host for State {
    async fn log(&mut self, level: LogLevel, message: String) {
        State::log(self, level, message).await
    }

    async fn utc_offset(&mut self) -> i32 {
        State::utc_offset(self).await
    }

    async fn settings(&mut self) -> String {
        State::settings(self).await
    }

    async fn get(&mut self, key: String) -> Option<Vec<u8>> {
        State::get(self, key).await
    }

    async fn set(&mut self, key: String, value: Vec<u8>) {
        State::set(self, key, value).await
    }

    async fn delete(&mut self, key: String) {
        State::delete(self, key).await
    }

    async fn keys(&mut self, prefix: String) -> Vec<String> {
        State::keys(self, prefix).await
    }

    async fn cache_get(&mut self, key: String) -> Option<String> {
        State::cache_get(self, key).await
    }

    async fn cache_put(&mut self, key: String, value: String, seconds: u32) {
        State::cache_put(self, key, value, seconds).await
    }

    async fn cache_forget(&mut self, key: String) {
        State::cache_forget(self, key).await
    }

    async fn cache_add(&mut self, key: String, value: String, seconds: u32) -> bool {
        State::cache_add(self, key, value, seconds).await
    }

    async fn cache_increment(&mut self, key: String, by: i64, seconds: u32) -> i64 {
        State::cache_increment(self, key, by, seconds).await
    }

    async fn lock(&mut self, name: String, seconds: u32) -> Option<String> {
        State::lock(self, name, seconds).await
    }

    async fn unlock(&mut self, name: String, owner: String) {
        State::unlock(self, name, owner).await
    }

    async fn throttle(&mut self, key: String, max: u32, seconds: u32) -> Option<u32> {
        State::throttle(self, key, max, seconds).await
    }

    async fn wait_turn(&mut self, key: String, max: u32, seconds: u32, within: u32) -> bool {
        State::wait_turn(self, key, max, seconds, within).await
    }

    async fn authenticated_user(&mut self) -> Option<larafin::extension::types::Account> {
        State::authenticated_user(self).await
    }

    async fn user(&mut self, id: String) -> Option<larafin::extension::types::Account> {
        State::user(self, id).await
    }

    async fn values(&mut self, prefix: String) -> Vec<(String, Vec<u8>)> {
        State::values(self, prefix).await
    }

    async fn increment(&mut self, key: String, by: i64) -> i64 {
        State::increment(self, key, by).await
    }

    async fn fetch(&mut self, request: Request) -> Result<Response, String> {
        State::fetch(self, request).await
    }

    async fn api(&mut self, request: Request) -> Result<Response, String> {
        State::api(self, request).await
    }

    async fn frames(&mut self, item: String, start_seconds: f64, end_seconds: f64, rate: f64) -> Result<Vec<Frame>, String> {
        State::frames(self, item, start_seconds, end_seconds, rate).await
    }

    async fn frame_strip(&mut self, item: String, step: f64, width: u32) -> Result<(Vec<u8>, u32), String> {
        State::frame_strip(self, item, step, width).await
    }

    async fn video_sheet(&mut self, video: Vec<u8>, count: u32, columns: u32) -> Result<Vec<u8>, String> {
        State::video_sheet(self, video, count, columns).await
    }

    async fn start_task(&mut self, name: String) -> Result<(), String> {
        State::start_task(self, name).await
    }

    async fn audio_fingerprint(&mut self, item: String, start_seconds: f64, end_seconds: f64) -> Result<Vec<u32>, String> {
        State::audio_fingerprint(self, item, start_seconds, end_seconds).await
    }

    async fn save_segments(&mut self, item: String, segments: Vec<Segment>) {
        State::save_segments(self, item, segments).await
    }

    async fn progress(&mut self, percent: f64) {
        State::progress(self, percent).await
    }

    async fn sign_in(&mut self, user: String) -> Result<(), String> {
        State::sign_in(self, user).await
    }

    async fn notify(&mut self, user: Option<String>, data: String) {
        State::notify(self, user, data).await
    }

    async fn send_mail(&mut self, mail: Mail) -> Result<(), String> {
        State::send_mail(self, mail).await
    }

    async fn translate(&mut self, key: String, params: Vec<(String, String)>, locale: Option<String>) -> String {
        State::translate(self, key, params, locale).await
    }

    async fn stream_open(&mut self, status: u16, headers: Vec<(String, String)>) -> Result<(), String> {
        State::stream_open(self, status, headers).await
    }

    async fn body_write(&mut self, chunk: Vec<u8>) -> Result<(), String> {
        State::body_write(self, chunk).await
    }
}
