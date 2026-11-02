from __future__ import annotations

import ssl
import unittest
from unittest import mock
import urllib.error
import urllib.request

from vnext.external_preflight import prepare_registry


class IndexAcquisitionTests(unittest.TestCase):
    def test_connection_and_body_timeouts_discard_failed_response_before_success(self) -> None:
        request = urllib.request.Request("https://index.crates.io/se/rd/serde")
        failed = mock.MagicMock()
        failed.__enter__.return_value.read.side_effect = TimeoutError("body timeout")
        complete = mock.MagicMock()
        complete.__enter__.return_value.read.return_value = b"complete index document\n"
        with (
            mock.patch.object(prepare_registry.urllib.request, "urlopen") as opened,
            mock.patch.object(prepare_registry.time, "sleep") as waited,
        ):
            opened.side_effect = [
                urllib.error.URLError(TimeoutError("handshake timeout")), failed, complete,
            ]
            self.assertEqual(
                prepare_registry.read_index_document(request), b"complete index document\n",
            )
            self.assertEqual(opened.call_count, 3)
            self.assertEqual(waited.call_args_list, [mock.call(1), mock.call(2)])
        failed.__exit__.assert_called_once()
        complete.__exit__.assert_called_once()

    def test_persistent_timeout_is_raised_after_three_attempts_without_another_wait(self) -> None:
        request = urllib.request.Request("https://index.crates.io/se/rd/serde")
        failure = TimeoutError("persistent timeout")
        with (
            mock.patch.object(prepare_registry.urllib.request, "urlopen", side_effect=failure) as opened,
            mock.patch.object(prepare_registry.time, "sleep") as waited,
            self.assertRaises(TimeoutError) as caught,
        ):
            prepare_registry.read_index_document(request)
        self.assertIs(caught.exception, failure)
        self.assertEqual(opened.call_count, 3)
        self.assertEqual(waited.call_args_list, [mock.call(1), mock.call(2)])

    def test_http_and_certificate_rejections_propagate_without_retry(self) -> None:
        request = urllib.request.Request("https://index.crates.io/se/rd/serde")
        failures = [
            urllib.error.HTTPError(request.full_url, 404, "Not Found", {}, None),
            urllib.error.URLError(ssl.SSLCertVerificationError("untrusted certificate")),
        ]
        for failure in failures:
            with (
                self.subTest(failure=type(failure).__name__),
                mock.patch.object(prepare_registry.urllib.request, "urlopen", side_effect=failure) as opened,
                mock.patch.object(prepare_registry.time, "sleep") as waited,
                self.assertRaises(urllib.error.URLError) as caught,
            ):
                prepare_registry.read_index_document(request)
            self.assertIs(caught.exception, failure)
            opened.assert_called_once_with(request, timeout=30)
            waited.assert_not_called()


if __name__ == "__main__":
    unittest.main()
