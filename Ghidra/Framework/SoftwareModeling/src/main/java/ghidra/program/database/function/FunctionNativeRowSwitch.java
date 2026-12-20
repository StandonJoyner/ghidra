/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 * 
 *      http://www.apache.org/licenses/LICENSE-2.0
 * 
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package ghidra.program.database.function;

/**
 * LS-6 M0 feature switch for the native Function row codec
 * ({@code ghidra.db.nativeFunctionRowCodec.enabled}, default off).
 * <p>
 * M0 ships the switch skeleton only: nothing in product code reads it and no
 * adapter is bound, so enabling the property changes no behaviour. The
 * {@code Function Data}, {@code Thunk Functions}, {@code Function Tags} and
 * {@code Function Tag Map} tables stay on the stock Java path. This is a
 * classification/evidence gate, not a second path selector (design §3.8,
 * DA219 ruling 5); even once a later milestone wires the kernel row codec to
 * this single seam, the kernel only takes the row when the global
 * {@code ghidra.db.nativeTable.*} switches are on, and turning this switch off
 * must reproduce the Java path with unchanged bytes (contract §10.7 rollback
 * clause).
 */
final class FunctionNativeRowSwitch {

	static final String ENABLED_PROP = "ghidra.db.nativeFunctionRowCodec.enabled";

	private FunctionNativeRowSwitch() {
	}

	/**
	 * @return true when the native Function row codec is switched on
	 */
	static boolean isEnabled() {
		return Boolean.parseBoolean(System.getProperty(ENABLED_PROP, "false").trim());
	}
}
